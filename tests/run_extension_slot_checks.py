# SPDX-License-Identifier: Apache-2.0
"""Exercise the public watch shell without a private checkout or paid archive."""
import argparse
import hashlib
import json
from pathlib import Path

from p67_tools_probe import ToolsProbe


def verify(ap, build):
    report = json.loads((build / "build-report.json").read_text())
    assert report["target_id"] == "p67-3.101.043"
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    intake = report["cube_intake"]
    pin, = intake["detached"]
    assert pin["id"] == "feature_pack" and not pin["default_enabled"]
    assert all(p["id"] not in ("feature_pack", "health_data_edit") for p in intake["packages"])
    assert not (build / "feature_pack.cube").exists()
    body = (build / "chaos-installer.bin").read_bytes()
    assert not any(k in body for k in (b"cube-feature_pack.bin", b"health_data_edit", "健康数据修改".encode()))
    m = ToolsProbe(ap, intake["packages"] + [pin])
    m.directories.add(b"/data/chaos")
    m.boot((build / "chaos_core.ko").read_bytes())
    assert not m.registrations and pin["published"].encode() not in m.files
    for data in (b"bad", bytes(pin["size_bytes"])):
        m.files[pin["inbox"].encode()] = data
        assert m.advance() == 1_000_000
        assert m.files[pin["status"].encode()] == b"unverified\n"
        assert not m.registrations and pin["published"].encode() not in m.files
    m.tick(150)  # switch from the worker task back to the UI owner
    m.root = m.mount(0)
    position = lambda label: m.nodes[m.card(label)]["style"][8]
    assert position("更多") < position("功能扩展包")
    control = m.card("功能扩展包")
    m.event(control, 7)
    m.frame(16)
    m.frame(4000)
    m.frame(4000)
    assert m.cards("未安装") and m.cards("支持Chaos开发")
    status, purchase = m.card("安装状态"), m.card("购买扩展包")
    assert not m.nodes[purchase]["events"] and not m.nodes[status]["events"]
    assert position("购买扩展包") - position("安装状态") == 120
    assert m.nodes[status]["size"] == (324, 112) and not m.cards("编辑")
    print("P67 public shell: detached slot, disabled checkout, wrong digest and empty purchase action passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    verify(args.ap.read_bytes(), args.build)
