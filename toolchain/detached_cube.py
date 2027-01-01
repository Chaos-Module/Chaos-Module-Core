# SPDX-License-Identifier: Apache-2.0
"""Metadata-only approvals for separately delivered, resource-free native Cubes."""
import json
import re

from toolchain.cube_package import MAX_PACKAGE, VERSION
from toolchain.signed_cube import fingerprint

RESERVED = {"feature_pack", "health_data_edit"}


def approval(directory, firmware):
    path = directory / "feature-pack.json"
    if not path.is_file():
        return None
    pin = json.loads(path.read_text())
    targets = {"n67-3.1.190": ("n67", "band9pro-3.1.190"),
               "p65-3.100.031": ("p65", "redmiwatch6-3.100.031"),
               "p67-3.101.043": ("p67", "band10pro-3.101.043")}
    legacy = firmware["target_id"] == "p67-3.101.043"
    required = {"id", "name", "target_id", "ap_sha256", "home_pages", "version_code", "update_public_key"}
    if legacy:
        required.update(("version", "package_sha256", "module_sha256", "module_offset", "module_bytes", "size_bytes"))
    if not isinstance(pin, dict) or pin.keys() != required:
        raise ValueError("Unexpected detached approval fields")
    if (pin["id"] != "feature_pack" or pin["name"] != "功能扩展包"
            or pin["target_id"] != firmware["target_id"] or pin["ap_sha256"] != firmware["ap_sha256"]
            or targets.get(pin["target_id"]) != (firmware["device_id"], firmware["cube_target"])):
        raise ValueError("Detached Cube identity does not match the exact target")
    code = pin["version_code"]
    if type(code) is not int or not (0 < code < 0xffffffff if legacy else code == 0):
        raise ValueError("Invalid migration version")
    pages = pin["home_pages"]
    if (not isinstance(pages, list) or not 1 <= len(pages) <= 16
            or any(type(page) is not int or not 1 <= page < 256 for page in pages)
            or len(set(pages)) != len(pages)):
        raise ValueError("Invalid detached home pages")
    digests = ["ap_sha256", "update_public_key"]
    if legacy:
        if (not isinstance(pin["version"], str) or len(pin["version"]) >= 16
                or not VERSION.fullmatch(pin["version"])):
            raise ValueError("Invalid migration version string")
        digests.extend(("package_sha256", "module_sha256"))
    for field in digests:
        if not isinstance(pin[field], str) or not re.fullmatch(r"[0-9a-f]{64}", pin[field]):
            raise ValueError("Invalid detached Cube digest")
    if legacy:
        for field in ("module_offset", "module_bytes", "size_bytes"):
            if type(pin[field]) is not int or not 0 < pin[field] <= MAX_PACKAGE:
                raise ValueError("Invalid detached Cube span")
        if pin["module_offset"] + pin["module_bytes"] > pin["size_bytes"]:
            raise ValueError("Detached module outside archive")
    if pin["update_public_key"] == "00" * 32:
        raise ValueError("Missing update public key")
    return dict(pin, resources=[], catalog_sha256=fingerprint(pin["update_public_key"]))
