#!/usr/bin/env python3
"""Exercise Core's delete page with the P67 ARM image and modeled firmware/VFS.

Usage: .venv-test/bin/python tests/run_cube_delete_confirmation_checks.py AP BUILD
No physical device or user deployment files are touched.
"""
import argparse
import hashlib
import json
from pathlib import Path

from run_motion_checks import MotionProbe
from run_p67_cube_intake_checks import PACKAGES


def verify(ap, build):
    report = json.loads((build / "build-report.json").read_text())
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    PACKAGES[:] = report["cube_intake"]["packages"]
    package = next(p for p in PACKAGES if p["id"] == "file_management")
    probe = MotionProbe(ap, package)
    probe.boot((build / "chaos_core.ko").read_bytes())
    probe.transfer((build / package["artifact"]).read_bytes())
    probe.mount(7)

    def select(text):
        # A transition can retain a hidden copy of the previous page.
        card, = (n["parent"] for h, n in probe.nodes.items() if shown(h)
                 and n["text"].replace("\n", "") == text and probe.nodes[n["parent"]]["events"])
        probe.click(card)
        probe.tick(250)
        probe.frame(4_000)

    def shown(handle):
        while handle in probe.nodes:
            node = probe.nodes[handle]
            if node["flags"] & 1:
                return False
            handle = node["parent"]
        return True

    def visible(*labels):
        texts = {node["text"] for handle, node in probe.nodes.items() if shown(handle)}
        return set(labels) <= texts

    def button(x):
        handle, = [handle for handle, node in probe.nodes.items()
                   if node["events"] and node.get("size") == (72, 72)
                   and shown(handle)
                   and node["style"].get(7) == x and node["style"].get(8) == 6]
        return handle

    select("文件管理")
    assert probe.visible("模块管理")
    assert any("未启用 版本号:" in n['text'].replace('\n','') and package['version'] in n['text'].replace('\n','')
               for n in probe.nodes.values())
    red=probe.nodes[probe.label("删除模块")['parent']]
    assert red['size']==(324,106) and red['style'][32]==0xFFF52427
    before = dict(probe.files)
    title = "删除模块"
    label = probe.label(title)
    card = probe.nodes[label["parent"]]
    assert len(title) * 32 <= card["size"][0] - 40
    select(title)
    assert visible("删除模块", "确认删除吗", "文件管理")
    assert not visible("模块管理")
    # Both controls share the full-page coordinates, outside scrolling content.
    back, trash = button(6), button(258)
    assert probe.nodes[back]["parent"] == probe.nodes[trash]["parent"]
    assert probe.nodes[trash]["style"][32] == 0xFFF52427
    probe.click(back)
    probe.tick(250)
    probe.frame(4_000)
    assert visible("模块管理", title)
    assert probe.files == before
    select(title)
    trash = button(258)
    probe.click(trash)
    # A second event before the timer redraw must not submit another request.
    probe.click(trash)
    probe.tick(250)
    probe.frame(4_000)
    assert visible("模块管理") and not visible("确认删除吗")
    probe.advance_ui()
    probe.tick(250)
    assert probe.paths["published"] not in probe.files
    assert probe.paths["module_path"] not in probe.files
    probe.frame(4_000)
    assert visible("暂无可管理模块")
    # Timer updates after deleting the old header must reference a live clock.
    probe.tick(250)
    print("Cube delete confirmation passed: full-page header, cancel, confirm, duplicate event, list refresh, live clock")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    verify(args.ap.read_bytes(), args.build)
