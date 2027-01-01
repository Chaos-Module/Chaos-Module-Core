#!/usr/bin/env python3
"""Artifact checks for a built Chaos target.

Verifies three things a compiler cannot:

  1. the .bin container parses and every declared resource is present intact;
  2. the core module is the right ELF for this loader contract;
  3. the page images are pixel-identical to the design frames outside the
     rectangles the runtime paints over.

Run after `python3 build.py --target p67-3.101.043`:

    python3 tests/verify_artifacts.py p67-3.101.043
"""

from __future__ import annotations

import struct
import tomllib
import argparse
import json
import hashlib
import zlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from toolchain.imagegen import decode_for_verify  # noqa: E402

WF_MAGIC = 0x1234A55A
PAIR_OFF = 0xA8
SCRIPT_OFF = 0x158
DEF_SIZE = 16

failures: list[str] = []


def check(cond: bool, msg: str) -> None:
    if not cond:
        failures.append(msg)


def artifact_target(directory: Path) -> str:
    """Probe is an output variant, never a target identity or asset namespace."""
    return directory.parent.name if directory.name in ("p2-probe", "cube-intake") else directory.name


def parse_container(blob: bytes) -> list[dict]:
    magic, = struct.unpack_from("<I", blob, 0)
    check(magic == WF_MAGIC, f"container magic 0x{magic:08X} != 0x{WF_MAGIC:08X}")
    preview_off, = struct.unpack_from("<I", blob, 0x20)
    check(0 < preview_off < len(blob), "preview offset outside container")

    count = None
    for i in range(11):
        cnt, off = struct.unpack_from("<II", blob, PAIR_OFF + i * 8)
        if cnt and cnt != 0x80000000 and off == SCRIPT_OFF:
            count = cnt
            break
    check(count is not None, "resource-count pair not found")
    count = count or 0

    records = []
    for i in range(count):
        base = SCRIPT_OFF + i * DEF_SIZE
        idx, res_type = struct.unpack_from("<H", blob, base)[0], blob[base + 3]
        off, length = struct.unpack_from("<II", blob, base + 8)
        check(idx == i, f"resource {i} declares index {idx}")
        check(0 < off and off + length <= len(blob), f"resource {i} out of bounds")
        body = blob[off:off + length]
        packed, = struct.unpack_from("<I", body, 0)
        data_len = packed & 0xFFFFFF
        name_len = packed >> 24
        name = body[20:20 + name_len].decode("ascii", "replace")
        payload = body[20 + name_len:20 + name_len + data_len]
        check(len(payload) == data_len, f"resource '{name}' truncated")
        records.append({"index": i, "type": res_type, "name": name, "payload": payload})
    return records


def verify_container(target_dir: Path) -> None:
    target = artifact_target(target_dir)
    report = json.loads((target_dir / "build-report.json").read_text(encoding="utf-8"))
    check(report["target_id"] == target, "build report target differs from output target")
    probe = target_dir.name == "p2-probe"
    cube_intake = target_dir.name == "cube-intake"
    # The legacy probe carries the old plug-in manager; Cube builds carry the
    # watch module manager instead.
    check(report.get("plugin_management_enabled") == probe, "unexpected plug-in manager flag")
    check(report.get("business_module_runtime") == ("legacy-probe" if probe else "cube"),
          "unexpected business module runtime in build report")
    check(("cube_intake" in report) == (not probe), "unexpected Cube intake report")
    packages = report.get("cube_intake", {}).get("packages", [])
    check(bool(packages) == cube_intake, "unexpected Cube package approvals")
    if not probe:
        check(report.get("cube_intake", {}).get("protocol") == 1, "missing native Cube delivery protocol")
    for package in packages:
        artifact = target_dir / package["artifact"]
        check(artifact.is_file(), "approved Cube artifact missing: " + package["id"])
        if artifact.is_file():
            body = artifact.read_bytes()
            check(len(body) == package["size_bytes"]
                  and hashlib.sha256(body).hexdigest() == package["package_sha256"],
                  "approved Cube package digest mismatch: " + package["id"])
            start, size = package["module_offset"], package["module_bytes"]
            check(0 < start < start + size <= len(body)
                  and hashlib.sha256(body[start:start + size]).hexdigest() == package["module_sha256"],
                  "approved Cube image range or digest mismatch: " + package["id"])
            profile = tomllib.loads((ROOT / "firmwares" / target / "profile.toml").read_text(encoding="utf-8"))
            if profile["loader"]["type"] == "n67-staged-owned-buffer":
                from toolchain.cube_package import inspect_package

                validated = inspect_package(artifact, profile)
                check("deployment" in validated and validated["deployment"] == package.get("deployment"),
                      "approved N67 load plan differs from the verified archive")
    core_version = tomllib.loads(
        (ROOT / "core/Cargo.toml").read_text(encoding="utf-8")
    )["package"]["version"]
    check(report.get("core_version") == core_version, "build report has a different Core version")
    delivery = report.get("module_delivery", {})
    if probe:
        check(delivery.get("protocol") == 2, "legacy probe omitted its module delivery catalog")
        check(delivery == report.get("p2_probe"), "legacy delivery report differs from the probe catalog")
    else:
        check("module_delivery" not in report and "p2_probe" not in report,
              "default Core advertises the legacy module delivery catalog")
    for module in delivery.get("modules", []):
        artifact = target_dir / module["artifact"]
        check(artifact.is_file(), "approved module artifact missing: " + module["id"])
        if artifact.is_file():
            body = artifact.read_bytes()
            check(len(body) == module["size_bytes"] and hashlib.sha256(body).hexdigest() == module["sha256"],
                  "approved module digest mismatch: " + module["id"])
    path = target_dir / "chaos-installer.bin"
    check(path.exists(), "chaos-installer.bin missing")
    if not path.exists():
        return
    blob = path.read_bytes()
    profile = tomllib.loads((ROOT / "firmwares" / target / "profile.toml").read_text(encoding="utf-8"))
    installer = profile["installer"]
    reported = report["installer"]
    version, = struct.unpack_from("<I", blob, 4)
    check(blob[0x28:0x34] == installer["watchface_id"].encode("ascii"),
          "watchface ID in the container differs from the target profile")
    check(version == installer["container_version"], "container version differs from the target profile")
    check(reported["watchface_id"] == installer["watchface_id"]
          and reported["container_version"] == version, "installer identity differs from the build report")
    # The theme name lives at +0x100 in the same 0xA8-byte header block. Stock
    # Lua faces and the editor export both carry it; an empty field is not a theme.
    theme = installer.get("watchface_style", "样式1").encode("utf-8")
    end = 0x100 + len(theme)
    check(blob[0x100:end] == theme and blob[end:0x148] == bytes(0x148 - end),
          "installer theme name missing from the container header")
    if target == "p67-3.101.043":
        check(blob[0x28:0x34] == b"979820260926" and version > 0x00010214,
              "P67 installer cannot update the 1.2.20 watchface")
    records = parse_container(blob)
    names = [r["name"] for r in records]
    if cube_intake:
        expected_cubes = sorted("_lua/_Lua/" + p["bundled_asset"] for p in packages
                                if p.get("bundled_asset"))
        installed_cubes = sorted(name for name in names if name.startswith("_lua/_Lua/cube-"))
        check(installed_cubes == expected_cubes, "watchface contains an unexpected or duplicate Cube")
        check("_lua/_Lua/pack.bin" not in names, "detached delivery asset in standard watchface")
        if report["cube_intake"].get("detached"):
            notices = [r["payload"] for r in records if r["name"] == "_lua/_Lua/crypto.LICENSE.txt"]
            for name in ("ed25519-dalek", "curve25519-dalek", "subtle"):
                check(len(notices) == 1 and (ROOT / "third_party" / name / "LICENSE").read_bytes() in notices[0],
                      f"missing {name} copyright notice")
    if not probe and "stb-image.LICENSE.txt" in " ".join(names):
        notice=next((r for r in records if r["name"]=="_lua/_Lua/stb-image.LICENSE.txt"),None)
        check(notice is not None and notice["payload"]==(ROOT/"third_party/stb/LICENSE").read_bytes(),
              "image decoder MIT notice missing from installer")
    if not probe and "stb-image.LICENSE.txt" in " ".join(names):
        notice=next((r for r in records if r["name"]=="_lua/_Lua/stb-image.LICENSE.txt"),None)
        check(notice is not None and notice["payload"]==(ROOT/"third_party/stb/LICENSE").read_bytes(),
              "image decoder MIT notice missing from installer")
    print(f"  container resources ({len(names)}): {', '.join(names)}")
    check(("_lua/_Lua/home_content.bin" in names)==probe,
          "reserved home business image must only ship in the legacy probe")
    # Stock watchfaces put the entry point and its images under _lua/_Lua/, and
    # the runtime looks there. A bare name is a container the device will load
    # but never run.
    for required in ("_lua/_Lua/loader.lua", "_lua/_Lua/chaos_core.bin",
                     "_lua/_Lua/loader_main.bin",
                     "_lua/_Lua/nav_back.bin", "_lua/_Lua/about_logo.bin",
                     "_lua/_Lua/scrolling_header.bin",
                     "_lua/_Lua/chaos_icon.bin", "_lua/_Lua/loader_reset.bin"):
        check(required in names, f"container missing '{required}'")
    check(("_lua/_Lua/home_header.bin" in names) == (target != "p65-3.100.031"),
          "the composite band header does not match the target")
    check(all(n.startswith("_lua/_Lua/") for n in names),
          "every resource must live under _lua/_Lua/")
    loader = next((r for r in records if r["name"] == "_lua/_Lua/loader.lua"), None)
    if loader:
        expected = ("local CORE_VERSION = " + json.dumps(core_version)).encode()
        check(expected in loader["payload"].splitlines(), "installer shows a different Core version")
    core = next((r for r in records if r["name"] == "_lua/_Lua/chaos_core.bin"), None)
    if core:
        check(core["payload"][:4] == b"\x7fELF", "packaged core is not an ELF")
        check((core_version + "\0").encode() in core["payload"],
              "packaged Core About page has a different version")
        marker = "插件管理\0" if probe else "模块管理\0"
        check(marker.encode() in core["payload"],
              "missing management entry in packaged Core")
        check((b"/data/chaos/p2.catalog\0" in core["payload"]) == probe,
              "unexpected legacy delivery service in packaged Core")
        check((b"/data/chaos/cube.catalog\0" in core["payload"]) == (not probe),
              "unexpected Cube delivery service in packaged Core")
    if target == "n67-3.1.190":
        check("_lua/_Lua/loader_autostart.bin" not in names, "N67 still ships the autostart page")
        from toolchain.n67_loader import build_bundle
        expected,_=build_bundle((target_dir/"chaos_core.elf").read_bytes(),"chaos_n67_load")
        packaged={r["name"].rsplit("/",1)[-1]:r["payload"] for r in records}
        check(packaged.get("chaos_core.n67b")==expected,"N67 transport does not correspond to current Core ELF")
        text=packaged.get("loader.lua",b"")
        check(b'local NATIVE_LOADER = true' in text,"N67 loader backend was not selected")
        check(b'local TARGET_DEVICE = "n67"' in text and b'local TARGET_FIRMWARE = "3.1.190"' in text,
              "N67 package contains another target identity")
        for name in ("n67_backend.bin","n67-stage1.bin","chaos_core.n67b"):
            body=packaged.get(name,b"")
            check(bool(body),"N67 package missing "+name)
            row=f'["{name}"] = {{size = {len(body)}, adler32 = {zlib.adler32(body)}}}'
            check(row.encode() in text,"incorrect N67 payload checksum: "+name)

    # Preview slot must be a decodable image, not a PNG file dropped in.
    preview_off = struct.unpack_from("<I", blob, 0x20)[0]
    first_off = min(r_off for r_off in
                    [struct.unpack_from("<I", blob, SCRIPT_OFF + i * DEF_SIZE + 8)[0]
                     for i in range(len(records))])
    prev = blob[preview_off:first_off]
    check(len(prev) >= 20, "preview slot is empty or truncated")
    if len(prev) >= 20:
        pmagic, _z, pw, ph, total = struct.unpack_from("<HHHHI", prev, 0)
        check(pmagic == 0x0410, f"preview magic 0x{pmagic:04X} != 0x0410")
        display = tomllib.loads((ROOT / "devices" / profile["device_id"] / "device.toml").read_text())["display"]
        check((pw, ph) == (display["width"], display["height"]), f"wrong preview size {pw}x{ph}")
        check(prev[12:16] == bytes.fromhex("e021a55a"), "preview missing RLE marker")
        check(12 + total == len(prev),
              f"preview length field {total} does not match slot {len(prev) - 12}")
        # The record only decodes when the +16 size word and the RLE stream agree;
        # the device reads the slot with the same rule, so decode it here.
        from toolchain.preview import decode_preview
        try:
            dw, dh, indices = decode_preview(blob, preview_off)
        except ValueError as error:
            check(False, f"preview record does not decode: {error}")
        else:
            check((dw, dh) == (pw, ph), "preview record decoded another size")
            check(len(indices) == 4 * 256 + pw * ph, "preview record decoded short")
        print(f"  preview              {pw}x{ph} {len(prev)} bytes (RLE, decoded)")

    script = next((r for r in records if r["name"] == "_lua/_Lua/loader.lua"), None)
    if script:
        check(b"Chaos Watchface Lua Loader" in script["payload"] or
              b"chaos-loader" in script["payload"], "loader.lua payload looks wrong")
        check(script["payload"] == (target_dir / "loader.lua").read_bytes(),
              "packaged loader differs from the validated script")
        if core:
            check(core["payload"] == (target_dir / "chaos_core.ko").read_bytes(),
                  "packaged KO differs from validated KO")
            from build import core_resources
            CORE_RESOURCES = core_resources(probe, device_id=profile["device_id"]) + [p["bundled_asset"] for p in packages if p.get("bundled_asset")]
            if report.get("cube_intake", {}).get("detached"):
                CORE_RESOURCES.append("purchase_qr.bin")
                from build import ASSET_SRC
                from toolchain.imagegen import decode_for_verify, decode_lvgl8
                qr = next(r["payload"] for r in records if r["name"].endswith("/purchase_qr.bin"))
                decoder = decode_lvgl8 if profile["ui_abi"] == "lvgl8" else decode_for_verify
                check(decoder(qr) == decode_for_verify((ASSET_SRC / "purchase_qr.bin").read_bytes()),
                      "purchase QR pixels or native image format differ")
            resources = {r["name"].rsplit("/",1)[-1]:r["payload"] for r in records}
            for package in packages:
                if package.get("bundled_asset"):
                    body = resources.get(package["bundled_asset"])
                    check(body == (target_dir / package["artifact"]).read_bytes(),
                          "bundled Cube differs from verified device-ready archive: " + package["id"])
                    check(package.get("default_enabled") is True, "bundled Cube is not enabled by default")
            digest=hashlib.sha256(target.encode()+b"\0")
            for name in sorted(CORE_RESOURCES):
                body=resources[name]
                digest.update(name.encode()+b"\0"+len(body).to_bytes(8,"little")+body)
            directory="/data/chaos/assets/"+digest.hexdigest()
            if target in ("p67-3.101.043", "p65-3.100.031"):
                directory = "/data/app/watchface/market/" + installer["watchface_id"] + "/_lua/_Lua"
                check(b"deploy_via_cp" not in script["payload"], "unexpected copy deployment")
            check(('local ASSETS_DIR = "'+directory+'"').encode() in script["payload"],
                  "loader resource directory differs from target")
            for name in CORE_RESOURCES:
                check((directory+"/"+name+"\0").encode() in core["payload"],
                      "Core and loader resource paths disagree: "+name)
            for name in CORE_RESOURCES+["chaos_core.bin"]:
                body=resources[name]
                row=f'["{name}"] = {{size = {len(body)}, adler32 = {zlib.adler32(body)}}}'
                check(row.encode() in script["payload"],"incorrect packaged checksum: "+name)



def verify_elf(target_dir: Path) -> None:
    path = target_dir / "chaos_core.ko"
    check(path.exists(), "chaos_core.ko missing")
    if not path.exists():
        return
    d = path.read_bytes()
    check(d[:4] == b"\x7fELF", "core is not an ELF")
    check(d[4] == 1, f"core EI_CLASS {d[4]} != ELFCLASS32")
    check(d[5] == 1, f"core EI_DATA {d[5]} != little endian")
    e_type, e_machine = struct.unpack_from("<HH", d, 16)
    check(e_type == 1, f"core e_type {e_type} != ET_REL")
    check(e_machine == 40, f"core e_machine {e_machine} != EM_ARM")

    e_shoff, = struct.unpack_from("<I", d, 32)
    e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", d, 46)
    secs = [struct.unpack_from("<IIIIIIIIII", d, e_shoff + i * e_shentsize)
            for i in range(e_shnum)]
    sh = secs[e_shstrndx]
    names = []
    for s in secs:
        end = d.find(b"\0", sh[4] + s[0])
        names.append(d[sh[4] + s[0]:end].decode("ascii", "replace"))
    profile = tomllib.loads((ROOT / "firmwares" / artifact_target(target_dir) / "profile.toml").read_text())
    explicit = profile["loader"].get("constructor_discovery") == "elf_entry"
    if explicit:
        from toolchain.elf_postprocess import validate_artifact
        validate_artifact(path, entry_symbol="chaos_core_init")
        check(".init_array" not in names, "P65 must not rely on a constructor array")
    for required in ((".text", ".data") if explicit else (".text", ".data", ".init_array")):
        check(required in names, f"core missing section {required}")
    # Exception index sections are not part of this loader contract.
    check(not any(n.startswith(".ARM.exidx") for n in names),
          "core still carries .ARM.exidx sections")
    print(f"  core sections: {', '.join(n for n in names if n)}")


def _compare_image(bin_path: Path, png_path: Path, crop, ignore: list[tuple[int, int, int, int]], omit_rows=None) -> None:
    """Compare a device bin against the design frame, skipping runtime-painted rects."""
    from PIL import Image

    if not bin_path.exists() or not png_path.exists():
        check(False, f"missing {bin_path.name} or its design source")
        return

    rgba, w, h = decode_for_verify(bin_path.read_bytes())
    im = Image.open(png_path).convert("RGBA")
    if crop:
        im = im.crop(crop)
    if omit_rows:
        first, end = omit_rows
        compact = Image.new("RGBA", (im.width, im.height - (end - first)))
        compact.paste(im.crop((0, 0, im.width, first)), (0, 0))
        compact.paste(im.crop((0, end, im.width, im.height)), (0, first))
        im = compact
    check(im.size == (w, h), f"{bin_path.name} size {w}x{h} != design {im.size}")
    if im.size != (w, h):
        return

    src = im.tobytes()
    dx = -(crop[0]) if crop else 0
    dy = -(crop[1]) if crop else 0
    moved = [(r[0] + dx, r[1] + dy, r[2], r[3]) for r in ignore]

    def skipped(x: int, y: int) -> bool:
        for rx, ry, rw, rh in moved:
            if rx <= x < rx + rw and ry <= y < ry + rh:
                return True
        return False

    diff = 0
    first = None
    for y in range(h):
        for x in range(w):
            if skipped(x, y):
                continue
            i = (y * w + x) * 4
            if rgba[i:i + 4] != src[i:i + 4]:
                diff += 1
                if first is None:
                    first = (x, y, rgba[i:i + 4].hex(), src[i:i + 4].hex())
    check(diff == 0, f"{bin_path.name}: {diff} pixels differ from design, first {first}")
    print(f"  {bin_path.name:22s} {w}x{h} pixels match design (skipped "
          f"{sum(r[2] * r[3] for r in moved)} px of live regions)")


def verify_images(target_dir: Path) -> None:
    from toolchain.assets import HOME_PAGES, LUA_PAGES, HEADER_H, CLOCK, transparent_home_header

    design = ROOT / "design" / "Chaos"
    assets = target_dir / "assets"
    target = artifact_target(target_dir)
    from PIL import Image
    # These two exact source exports are checked in, independent of design/.
    sources = ROOT / "loader/watchface/assets"
    for name in ("nav_back", "about_logo"):
        rgba, width, height = decode_for_verify((assets / f"{name}.bin").read_bytes())
        source = Image.open(sources / f"{name}.png").convert("RGBA")
        check(source.size == (width,height), f"{name}: exported dimensions changed")
        if name == "about_logo":
            background=Image.new("RGBA",source.size,(38,38,38,255))
            background.alpha_composite(source)
            source=background
        delta=max(abs(a-b) for a,b in zip(rgba,source.tobytes()))
        check(delta <= (8 if name=="about_logo" else 0), f"{name}: unexpected palette/pixel difference {delta}")
        print(f"  {name}.bin          export checked; max channel difference={delta}")
    if target == "p65-3.100.031":
        from build import loader_resources
        from toolchain.assets import without_autostart_row
        from toolchain.imagegen import encode_i8
        from toolchain.wide_display import reflow
        check(not (assets / "loader_autostart.bin").exists(), "P65 retained an unused autostart image")
        for name in loader_resources("p65") + ["home_header.bin", "scrolling_header.bin"]:
            raw = (sources / name).read_bytes()
            if name in ("loader_settings.bin", "home_header.bin"):
                pixels, width, height = decode_for_verify(raw)
                if name == "loader_settings.bin":
                    pixels, width, height = without_autostart_row(pixels, width, height)
                else:
                    pixels = transparent_home_header(pixels, width, height)
                raw = encode_i8(pixels, width, height)[0]
            actual = decode_for_verify((assets / name).read_bytes())
            height = {"home_header.bin": 80, "scrolling_header.bin": 114}.get(name, 514)
            check(actual[1:] == (432, height), f"wrong P65 geometry for {name}")
            check(actual == decode_for_verify(reflow(name, raw)), f"wrong P65 pixels for {name}")
        return
    legacy_home = (assets / "home_content.bin").exists()
    if not legacy_home:
        fade = decode_for_verify((assets / "scrolling_header.bin").read_bytes())
        original_fade = decode_for_verify((sources / "scrolling_header.bin").read_bytes())
        assert fade[1:] == original_fade[1:] == (336, 102)
        assert fade[0][3::4] == original_fade[0][3::4], "header gradient changed"
    original, width, height = decode_for_verify((sources / "home_header.bin").read_bytes())
    packaged = decode_for_verify((assets / "home_header.bin").read_bytes())
    expected = original if legacy_home else transparent_home_header(original, width, height)
    check(packaged == (expected, width, height), "the home header artwork differs from its Figma export")
    if not legacy_home:
        original_on_black = Image.new("RGBA", (width, height), "black")
        actual_on_black = original_on_black.copy()
        original_on_black.alpha_composite(Image.frombytes("RGBA", (width, height), original))
        actual_on_black.alpha_composite(Image.frombytes("RGBA", (width, height), packaged[0]))
        check(actual_on_black.tobytes() == original_on_black.tobytes(),
              "the gradient changed the static home header artwork")
    if legacy_home:
        _, width, height = decode_for_verify((assets / "home_content.bin").read_bytes())
        check((width,height)==(336,400), "legacy homepage image has invalid dimensions")
    for name, spec in {**LUA_PAGES, **HOME_PAGES}.items():
        if name in ("home_header", "home_content") and not legacy_home:
            continue
        if target == "n67-3.1.190" and name == "loader_autostart":
            check(not (assets / "loader_autostart.bin").exists(), "N67 retained an unused autostart image")
            continue
        if "checked_source" not in spec and not design.exists():
            print(f"  {name}: local design source absent; skipping pixel comparison")
            continue
        _compare_image(
            assets / f"{name}.bin",
            (sources / spec["checked_source"]) if "checked_source" in spec else design / spec["source"],
            spec["crop"],
            [(r["x"], r["y"], r["w"], r["h"]) for r in spec["clears"]],
            omit_rows=(259,343) if target == "n67-3.1.190" and name == "loader_settings" else None,
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", nargs="?", default="p67-3.101.043")
    variants = parser.add_mutually_exclusive_group()
    variants.add_argument("--p2-probe", action="store_true", help="Verify the legacy probe installer")
    variants.add_argument("--cube-intake", action="store_true", help="Verify the Cube intake installer")
    args = parser.parse_args()
    target_dir = ROOT / "dist" / args.target
    if args.p2_probe:
        target_dir /= "p2-probe"
    if args.cube_intake:
        target_dir /= "cube-intake"
    if not target_dir.exists():
        print(f"no build output at {target_dir}")
        return 1

    print(f"[1/3] container  {target_dir}")
    verify_container(target_dir)
    print(f"[2/3] core module")
    verify_elf(target_dir)
    print(f"[3/3] page images")
    verify_images(target_dir)

    if failures:
        print("\nFAILURES:")
        for f in failures:
            print("  - " + f)
        return 1
    print("\nALL ARTIFACT CHECKS PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
