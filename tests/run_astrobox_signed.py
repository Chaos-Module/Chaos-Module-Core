"""Build a test-only trust profile in a temporary tree. Never alter release pins."""

import argparse
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
from types import SimpleNamespace
from unittest.mock import patch

from run_astrobox_v5 import Band, STORE, ROOT, ADDR
import build
from toolchain.cube_authoring import package
from toolchain.signed_cube import create_key, sign


def check(root, ap, source, plugin):
    sys.path.insert(0, str(plugin / "backend"))
    import model, wire

    target = "p67-3.101.043"
    key = root / "fixture.pem"
    profiles = root / "profiles"
    shutil.copytree(build.FIRMWARES_DIR / target, profiles / target)
    path = profiles / target / "feature-pack.json"
    pin = json.loads(path.read_text())
    pin["update_public_key"] = create_key(key)
    path.write_text(json.dumps(pin))
    out = root / "device"
    with (
        patch.object(build, "FIRMWARES_DIR", profiles),
        patch.object(build, "BUILD_DIR", root / "objects"),
    ):
        build.build_target(
            target,
            False,
            core_only=True,
            approved_cubes=[source / "brightness.cube"],
            bundle_cubes=True,
            output_dir=out,
        )
    report = json.loads((out / "build-report.json").read_text())
    (item,) = report["cube_intake"]["detached"]
    assert item["update_public_key"] == pin["update_public_key"]
    _, fw, _ = build.load_target_config(target)
    # An inert constructor is sufficient. The signed slot is disabled so no
    # release-specific business module or publisher credentials are needed.
    src = root / "sample.c"
    src.write_text(
        "volatile int value; __attribute__((constructor)) static void init(void){value=1;}"
    )
    subprocess.run(
        [
            "clang",
            "--target=thumbv8m.main-none-eabi",
            "-mfloat-abi=soft",
            "-ffreestanding",
            "-c",
            src,
            "-o",
            root / "sample.o",
        ],
        check=True,
    )
    subprocess.run(
        ["ld.lld", "-r", "-o", root / "sample.ko", root / "sample.o"], check=True
    )

    def fixture(code):
        path = root / "fixture.cube"
        package(
            path,
            dict(
                id=pin["id"], name=pin["name"], version=f"0.2.{code}", version_code=code
            ),
            fw,
            (root / "sample.ko").read_bytes(),
            struct.pack("<IHHI", 0x1019, 90, 90, 360) + bytes(90 * 90 * 4),
        )
        return sign(path.read_bytes(), fw, pin, key, host_min_size=252, pages=[3])[1]

    class DisabledBand(Band):
        def boot(self, image):
            self.files[item["enabled_path"].encode()] = b"0"
            self.managed.update(x.encode() for x in item["updates"].values())
            self.managed.update(
                item[k].encode()
                for k in (
                    "stage",
                    "module_stage",
                    "status_stage",
                    "load_result_stage",
                    "enabled_stage",
                )
            )
            super().boot(image)

    band = DisabledBand(ap, out)
    band.worker_instruction_budget = 180_000_000
    band.choose("生成配对密钥")
    host = SimpleNamespace(
        transport=band,
        device=SimpleNamespace(get_connected_device_list=lambda: [{"addr": ADDR}]),
    )
    model.credential = lambda addr: str(root / "pair.key")
    c = model.Controller()
    c.connect(host, ADDR, band.files[STORE][4:20].hex())
    band.tick(250)
    for r in c.view["rights"][:5]:
        band.choose(r["name"])
        if r["sensitive"]:
            band.choose("确认长期允许")
    c.sync(host)

    def deliver(data, update, expected=0):
        c.preview(data)
        p = c.view["preview"]
        assert p["update"] == update
        c.begin(host, p["sha256"])
        while c.job == "transfer":
            c.step(host)
        band.advance()
        try:
            c.step(host)
        except wire.Failure as e:
            assert e.code == expected, e
            c.fail(host, e)
        else:
            assert not expected and c.job is None
            assert c.view["modules"][p["index"]]["version"] == p["version"]

    a, b = fixture(3), fixture(4)
    deliver(a, False)
    deliver(b, True)
    deliver(a, True, 4)
    deliver(b[:-1] + bytes([b[-1] ^ 1]), True, 10)
    print(
        "Signed ARM test profile passed install, update, downgrade rejection and invalid signature rejection"
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for name in ["ap", "source", "plugin"]:
        p.add_argument(name, type=Path)
    args = p.parse_args()
    with tempfile.TemporaryDirectory(dir=ROOT / "build") as tmp:
        check(Path(tmp), args.ap.read_bytes(), args.source, args.plugin)
