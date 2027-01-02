#!/usr/bin/env python3
"""Unified build entry point for Chaos.

    python3 build.py --list-targets
    python3 build.py --all
    python3 build.py --target p67-3.101.043
    python3 build.py --target p67-3.101.043 --core
    python3 build.py --target p67-3.101.043 --clean
    python3 build.py --target p67-3.101.043 --regen-assets

`--regen-assets` re-derives the page images from `design/`, which is a local,
uncommitted reference. A normal build uses the checked-in bins and therefore
works on a clean checkout with no design source present.
"""

import argparse
import os
import zlib
import hashlib
import json
import shutil
import subprocess
import sys
import tomllib
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent
FIRMWARES_DIR = ROOT / "firmwares"
DEVICES_DIR = ROOT / "devices"
DIST_DIR = ROOT / "dist"
BUILD_DIR = ROOT / "build"
DESIGN_DIR = ROOT / "design" / "Chaos"
ASSET_SRC = ROOT / "loader" / "watchface" / "assets"
LINKER_SCRIPT = ROOT / "toolchain" / "module.ld"

# Resources the loader needs on the device, copied verbatim into the package.
LOADER_RESOURCES = [
    "loader_main.bin",
    "loader_settings.bin",
    "loader_log.bin",
    "loader_autostart.bin",
    "loader_reset.bin",
    "loader_incompatible.bin",
]

# Resources Chaos Core reads at runtime from /data/chaos/assets/.
N67_NOTICE_ICON = "notice_icon.bin"
CORE_RESOURCES = [
    "home_header.bin",
    "nav_back.bin",
    "scrolling_header.bin",
    "about_logo.bin",
    "chaos_icon.bin",
    # 设置页行图标：系统设置列表的行高比应用列表小，112 的图标会被裁。
    "settings_chaos_icon.bin",
    # 文件与模块共用的删除页图标（Figma 40:423）由 Core 渲染，必须随包部署。
    "delete_confirm.bin",
    "delete_symbol.bin",
    "keyboard_collapse.bin",
    "keyboard_confirm.bin",
    "keyboard_send.bin",
    "keyboard_more.bin",
    "keyboard_candidates.bin",
    "keyboard_shift.bin",
    "keyboard_caps.bin",
    "keyboard_backspace.bin",
    "keyboard_numeric_delete.bin",
    "keyboard_space.bin",
    "keyboard_english.bin",

]


def discover_targets(*, pending: bool = False) -> list[str]:
    if not FIRMWARES_DIR.exists():
        return []
    targets = []
    for path in sorted(FIRMWARES_DIR.glob("*/profile.toml")):
        with path.open("rb") as stream:
            ready = tomllib.load(stream).get("native_ready", True)
        if type(ready) is not bool:
            raise ValueError(f"invalid native_ready in {path}")
        if ready != pending:
            targets.append(path.parent.name)
    return targets


def load_target_config(target_id: str) -> tuple[dict, dict, list[dict]]:
    fw_dir = FIRMWARES_DIR / target_id
    profile_path = fw_dir / "profile.toml"
    if not profile_path.exists():
        raise SystemExit(f"Error: unknown target '{target_id}' (missing {profile_path})")

    with profile_path.open("rb") as f:
        fw_profile = tomllib.load(f)
    if fw_profile.get("schema") != 1 or fw_profile.get("target_id") != target_id:
        raise SystemExit(f"Error: firmware profile target/schema mismatch for {target_id}")

    if fw_profile.get("native_ready", True) is not True:
        raise SystemExit(f"Error: {target_id} native ABI verification incomplete")
    device_id = fw_profile["device_id"]
    device_path = DEVICES_DIR / device_id / "device.toml"
    if not device_path.exists():
        raise SystemExit(f"Error: missing device profile {device_path}")

    with device_path.open("rb") as f:
        dev_profile = tomllib.load(f)
    if dev_profile.get("schema") != 1 or dev_profile.get("device_id") != device_id:
        raise SystemExit(f"Error: device profile identity/schema mismatch for {target_id}")
    backend = fw_profile.get("loader", {}).get("type")
    ui_abi = fw_profile.get("ui_abi")
    expected_ui = {"nuttx-modlib-elf32-rel": "lvgl9", "n67-staged-owned-buffer": "lvgl8"}
    if backend not in expected_ui or ui_abi != expected_ui[backend] or dev_profile.get("loader", {}).get("family") != backend:
        raise SystemExit(f"Error: unsupported loader/UI ABI combination for {target_id}")
    explicit = fw_profile["loader"].get("constructor_discovery") == "elf_entry"
    if explicit != (target_id == "p65-3.100.031"):
        raise SystemExit(f"Error: unexpected native entry convention for {target_id}")
    if backend == "n67-staged-owned-buffer":
        from toolchain.n67_loader import AP_SHA256
        if fw_profile.get("ap_sha256") != AP_SHA256.hex():
            raise SystemExit("Error: N67 staged loader requires its exact verified AP identity")

    layout = fw_profile.get("native_layout", "standard")
    if layout not in ("standard", "p67_v4") or (layout == "p67_v4") != (target_id == "p67-4.103.053"):
        raise SystemExit(f"Error: native layout mismatch for {target_id}")
    if target_id != f"{device_id}-{fw_profile['firmware_version']}" or not re.fullmatch(
            "[0-9a-f]{64}", fw_profile["ap_sha256"]) or fw_profile["ap_sha256"] == "0" * 64:
        raise SystemExit(f"Error: invalid firmware identity for {target_id}")

    symbols: list[dict] = []
    sym_dir = fw_dir / "symbols"
    if sym_dir.exists():
        for sym_file in sorted(sym_dir.glob("*.toml")):
            with sym_file.open("rb") as f:
                table = tomllib.load(f)
            if table.get("target_id", target_id) != target_id or table.get("schema", 1) != 1:
                raise SystemExit(f"Error: wrong symbol target/schema in {sym_file}")
            if layout == "p67_v4" and table.get("target_id") != target_id:
                raise SystemExit(f"Error: missing exact symbol target in {sym_file}")
            for sym in table["symbol"]:
                value = sym["address"]
                if (type(value) is not int or not 0 <= value <= 0xffffffff
                        or sym.get("isa") not in ("thumb", "data")
                        or (sym["isa"] == "thumb" and (value < 3 or value % 2 == 0))
                        or sym.get("status") not in ("static", "static_recovered", "device_proven")):
                    raise SystemExit(f"Error: invalid binding {sym['name']} in {sym_file}")
                symbols.append(sym)

    if not symbols:
        raise SystemExit(f"Error: no symbols declared for {target_id}")
    return dev_profile, fw_profile, symbols


def settings_bindings(abi: dict, target_id: str) -> list[str]:
    if abi.get("backend") == "fixed_children":
        keys = ("page_key", "rows", "ram_start", "ram_end")
        if (target_id != "p65-3.100.031" or any(type(abi.get(key)) is not int for key in keys)
                or tuple(abi[key] for key in keys) != (0x00160000, 12, 0x3C000000, 0x3E000000)):
            raise SystemExit("Error: wrong native settings page layout")
        return [f"pub const SETTINGS_{key.upper()}: u32 = 0x{abi[key]:X};" for key in keys]
    if target_id == "p65-3.100.031" or abi.get("backend", "adapter") != "adapter":
        raise SystemExit("Error: unexpected settings ABI backend")
    original = abi.get("original_vtable", [])
    if len(original) != 10 or any(type(v) is not int or not 0 <= v <= 0xffffffff for v in original):
        raise SystemExit("Error: settings ABI needs ten u32 callback words")
    if any(original[i] & 1 == 0 for i in (1, 2, 3, 5)):
        raise SystemExit("Error: settings ABI callbacks must be Thumb pointers")
    scalar_keys = ("live_vtable_offset", "ram_start", "ram_end", "min_rows", "max_rows")
    if any(type(abi.get(key)) is not int or not 0 <= abi[key] <= 0xffffffff
           for key in scalar_keys):
        raise SystemExit("Error: settings ABI fields must be u32 integers")
    if any(abi[key] % 4 for key in scalar_keys[:3]):
        raise SystemExit("Error: settings ABI table and RAM bounds must be word aligned")
    if (abi["ram_start"] == 0 or abi["ram_start"] > abi["ram_end"]
            or abi["ram_end"] + abi["live_vtable_offset"] + 40 > 0x100000000):
        raise SystemExit("Error: settings ABI RAM range/table span is invalid")
    if not 1 <= abi["min_rows"] <= abi["max_rows"] < 0xffffffff:
        raise SystemExit("Error: settings ABI row range is invalid")
    return [
        "pub const SETTINGS_ORIGINAL_VTABLE: [u32; 10] = [",
        *[f"    0x{value:08X}," for value in original], "];",
        *[f"pub const SETTINGS_{key.upper()}: u32 = 0x{abi[key]:X};"
          for key in scalar_keys],
    ]


def generate_bindings(symbols: list[dict], target_id: str, out_path: Path) -> None:
    """Emit the target's symbol table.

    The rest of Core never mentions an address: it asks this table for a
    pointer by name. Adding or re-targeting a symbol is a toml edit, not a code
    edit, and a missing symbol is a compile error rather than a runtime jump
    into nowhere.
    """
    seen = set()
    fields, values = [], []
    for sym in symbols:
        ident = sym["name"].lower()
        if ident in seen:
            raise SystemExit(f"Error: duplicate symbol '{sym['name']}' across symbol files")
        seen.add(ident)
        fields.append(f"    pub {ident}: usize,")
        values.append(f"    {ident}: 0x{sym['address']:08X},")

    abi_path = FIRMWARES_DIR / target_id / "abi" / "settings.toml"
    if not abi_path.exists():
        raise SystemExit(f"Error: missing settings ABI for {target_id}")
    with abi_path.open("rb") as f:
        abi = tomllib.load(f)
    if abi.get("schema") != 1 or abi.get("target_id") != target_id:
        raise SystemExit(f"Error: settings ABI target/schema mismatch for {target_id}")
    settings_lines = settings_bindings(abi, target_id)

    io_path = FIRMWARES_DIR / target_id / "abi" / "io.toml"
    if not io_path.exists():
        raise SystemExit(f"Error: missing file IO ABI for {target_id}")
    with io_path.open("rb") as f:
        io_abi = tomllib.load(f)
    if io_abi.get("schema") != 1 or io_abi.get("target_id") != target_id:
        raise SystemExit(f"Error: file IO ABI target/schema mismatch for {target_id}")
    io_keys = ("o_rdonly", "o_wronly", "o_creat", "o_trunc")
    if "o_nofollow" in io_abi:
        io_keys += ("o_nofollow",)
    flags = [io_abi.get(key) for key in io_keys]
    if (any(type(flag) is not int or not 0 < flag <= 0x40000000
            or flag & (flag - 1) for flag in flags) or len(set(flags)) != len(flags)):
        raise SystemExit("Error: file IO flags must be distinct positive i32 bits")

    lines = [
        "// Auto-generated by build.py from firmwares/<target>/{symbols/*.toml,abi/*.toml}",
        "// Do not edit: change the toml and rebuild.",
        "",
        f"pub const TARGET_ID: &str = \"{target_id}\";",
        "",
        "pub struct Symbols {",
        *fields,
        "}",
        "",
        "pub static SYMBOLS: Symbols = Symbols {",
        *values,
        "};",
        "",
        *settings_lines,
        *[f"pub const FS_{key.upper()}: i32 = 0x{io_abi[key]:X};" for key in io_keys],
        "",
    ]

    connect_path = FIRMWARES_DIR / target_id / "abi" / "connect.toml"
    if connect_path.exists():
        with connect_path.open("rb") as f:
            connect_abi = tomllib.load(f)
        if connect_abi.get("schema") != 1 or connect_abi.get("target_id") != target_id:
            raise SystemExit(f"Error: L2 connect ABI target/schema mismatch for {target_id}")
        connect_keys = ("connections", "rx_callback_offset", "mtu_offset",
                        "l2_channel", "l2_opcode", "packet_size")
        if target_id == "n67-3.1.190" or "timer_size" in connect_abi:
            connect_keys += ("owner_loop", "bt_loop", "timer_size")
        if any(type(connect_abi.get(key)) is not int or not 0 <= connect_abi[key] <= 0xffffffff
               for key in connect_keys):
            raise SystemExit("Error: L2 connect ABI fields must be u32 integers")
        lines += [
            "pub mod connect {",
            *[f"    pub const {key.upper()}: usize = 0x{connect_abi[key]:X};"
              for key in connect_keys],
            "}",
            "",
        ]
    content = "\n".join(lines)
    # Cargo watches source mtimes. Rewriting an identical generated table on
    # every invocation needlessly recompiles Core, including installer-only work.
    if not out_path.exists() or out_path.read_text(encoding="utf-8") != content:
        out_path.write_text(content, encoding="utf-8")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def generate_identity(device: dict, firmware: dict, output: Path) -> None:
    fields = {"DEVICE_NAME": device["device_name"],
              "FIRMWARE_VERSION": firmware["firmware_version"],
              "FIRMWARE_BUILD": firmware["firmware_build"]}
    if any(not isinstance(v,str) or not v or len(v.encode()) >= 256
           or any(c in v for c in '\x00\r\n') for v in fields.values()):
        raise ValueError("invalid runtime device identity")
    lines = ["// Generated from the selected Device/Firmware profiles by build.py."]
    for key,value in fields.items():
        literal=json.dumps(value,ensure_ascii=False)[:-1] + '\\0"'
        lines.append(f"pub const {key}: &[u8] = {literal}.as_bytes();")
    if device["device_id"] in ("p65", "p67", "n67"):
        ap_size = firmware.get("ap_size_bytes")
        if type(ap_size) is not int or not 0 < ap_size <= 0x0D000000 - 0x0C0C0000:
            raise ValueError(f"invalid {device['device_id'].upper()} AP size")
        lines.append(f"pub const AP_SIZE_BYTES: u32 = {ap_size};")
    cells = firmware["boot_identity"]
    build_key = cells.get("build_property", "ro.build.customer_version")
    if build_key not in ("ro.build.customer_version", "ro.build.id"):
        raise ValueError("invalid build property")
    lines.append(f'pub const BUILD_PROPERTY: &[u8] = b"{build_key}\\0";')
    match_build = cells.get("match_build", True)
    if type(match_build) is not bool:
        raise ValueError("invalid runtime identity policy")
    lines.append(f"pub const REQUIRE_BUILD_IDENTITY: bool = {str(match_build).lower()};")
    terminator = cells.get("terminator", "nul")
    if terminator not in ("nul", "lf"):
        raise ValueError("invalid boot identity terminator")
    lines.append(f"pub const BOOT_TERMINATOR: u8 = {10 if terminator == 'lf' else 0};")
    start, end = cells["readable_start"], cells["readable_end"]
    if any(type(v) is not int for v in (start, end)) or not 0 < start < end <= 0x100000000:
        raise ValueError("invalid boot identity read-only range")
    for key in ("version_address", "build_address"):
        address = cells[key]
        value = fields["FIRMWARE_VERSION" if key == "version_address" else "FIRMWARE_BUILD"]
        if type(address) is not int or not start <= address <= end - len(value.encode()) - 1:
            raise ValueError("invalid read-only boot identity cell")
        lines.append(f"pub const BOOT_{key.upper()}: usize = 0x{address:08X};")
    if resident := firmware["loader"].get("resident_image"):
        fields = ["text_address_offset", "text_size_offset"]
        if "data_address_offset" in resident or "data_size_offset" in resident:
            fields += ["data_address_offset", "data_size_offset"]
        if any(key not in resident for key in fields) or len({resident[key] for key in fields}) != len(fields):
            raise ValueError("missing or overlapping resident image fields")
        for key in fields:
            offset = resident[key]
            if type(offset) is not int or not 0 < offset <= 252 or offset % 4:
                raise ValueError("invalid resident image word offset")
            lines.append(f"pub const RESIDENT_{key.upper()}: usize = 0x{offset:X};")
    content='\n'.join(lines)+'\n'
    if not output.exists() or output.read_text(encoding="utf-8")!=content:
        output.write_text(content)


def core_resources(legacy_home: bool = False, bundled: tuple[str, ...] = (), *, device_id: str = "p67") -> list[str]:
    # The watch header is composed from live labels and two independent
    # actions. The band-only composite is not referenced by the watch Core.
    common = [name for name in CORE_RESOURCES if device_id != "p65" or name != "home_header.bin"]
    if device_id == "n67":
        common.append(N67_NOTICE_ICON)
    return common + (["home_content.bin"] if legacy_home else []) + list(bundled)


def core_asset_directory(target_id: str, source: Path = ASSET_SRC, *, legacy_home: bool = False,
                         bundled: tuple[str, ...] = ()) -> str:
    """Immutable resource namespace, shared verbatim by the KO and installer."""
    digest = hashlib.sha256(target_id.encode() + b"\0")
    for name in sorted(core_resources(legacy_home, bundled, device_id=target_id.split("-")[0])):
        body = (source / name).read_bytes()
        digest.update(name.encode() + b"\0" + len(body).to_bytes(8, "little") + body)
    return "/data/chaos/assets/" + digest.hexdigest()


def watchface_identity(device_id: str, firmware_version: str, *, theme: bool = False) -> tuple[str, str] | None:
    """Only targets with a complete, read-only build property use this gate."""
    target = f"{device_id}-{firmware_version}"
    profile = tomllib.loads((FIRMWARES_DIR / target / "profile.toml").read_text())
    if (profile["target_id"] != target or profile["device_id"] != device_id
            or profile["firmware_version"] != firmware_version):
        raise ValueError("watchface profile identity mismatch")
    cells = profile["boot_identity"]
    key = cells.get("build_property")
    legacy_theme = theme and target == "p67-3.101.043"
    if legacy_theme:
        key = profile["installer"].get("theme_build_property")
        if key != "ro.build.customer_version":
            raise ValueError("missing P67 v3 theme build identity")
    elif key != "ro.build.id":
        if profile.get("native_layout") == "p67_v4":
            raise ValueError("P67 v4 requires the exact build property")
        return None
    build_id = profile["firmware_build"]
    if ((not legacy_theme and (cells.get("match_build") is not True or cells.get("terminator") != "lf"))
            or not re.fullmatch(r"[A-Za-z0-9_.:-]{1,255}", build_id)):
        raise ValueError("invalid watchface build identity")
    return build_id, key


def watchface_helper(name: str) -> str:
    check = (ROOT / "loader/watchface" / f"{name}.lua").read_text(encoding="utf-8")
    return f"(function()\n{check}\n  end)()"


def render_firmware_check(device_id: str, firmware_version: str, *, theme: bool = False) -> str:
    if (device_id, firmware_version) == ("p65", "3.100.031") and not theme:
        # REV_INFO is not ro.build.id on this image. The full read-only
        # property file identifies this build; the native entry also checks
        # both firmware strings in flash before touching any OS service.
        profile = tomllib.loads((FIRMWARES_DIR / "p65-3.100.031/profile.toml").read_text())
        cells = profile["boot_identity"]
        digest = cells["build_prop_sha256"]
        if (profile["target_id"] != f"{device_id}-{firmware_version}" or cells["build_prop_bytes"] != 159
                or not re.fullmatch(r"[0-9a-f]{64}", digest)):
            raise ValueError("invalid P65 installer identity")
        return f"""function()
  local props, err = read_all("/etc/build.prop")
  if err or not props then return "未知", false, "无法读取固件版本" end
  local version = props:match("^ro%.build%.version=([^\\r\\n]+)")
  local ok = #props == {cells['build_prop_bytes']} and version == TARGET_FIRMWARE
      and sha256(props) == "{digest}"
  return version or "未知", ok, ok and "" or "固件版本不匹配"
end"""
    identity = watchface_identity(device_id, firmware_version, theme=theme)
    if identity is None:
        return "false"
    build_id, key = identity
    return f"""(function()
  local read = {watchface_helper("identity")}
  return function() return read(TARGET_FIRMWARE, {json.dumps(build_id)}, {json.dumps(key)}) end
end)()"""


def watchface_component(name: str) -> str:
    path = ROOT / 'modules/Chaos-UI-Components/lua' / f'{name}.lua'
    return '(function()\n' + path.read_text(encoding='utf-8') + '\nend)()'


def watchface_file_digest() -> str:
    """Local read and SHA-256 helpers shared by firmware-gated carriers."""
    return (ROOT / "loader/watchface/file_digest.lua").read_text("utf-8")


def render_presentation(source: str, core_version: str, device_id: str, firmware_version: str,
                        *, artwork: dict[str, str] | None = None) -> str:
    marker="false -- @CHAOS_CORE_VERSION@"
    if source.count(marker)!=1 or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.+-]+)?",core_version):
        raise ValueError("invalid Core version or loader template")
    if not re.fullmatch(r"[a-z][a-z0-9_]*", device_id) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", firmware_version):
        raise ValueError("invalid loader target identity")
    display = tomllib.loads((DEVICES_DIR / device_id / "device.toml").read_text())["display"]
    width, height = display["width"], display["height"]
    if (width, height) not in ((336, 480), (432, 514)):
        raise ValueError("unsupported installer display")
    deployment = "-- @CHAOS_DEPLOYMENT@" in source
    if deployment:
        if source.count("-- @CHAOS_DEPLOYMENT@") != 1:
            raise ValueError("duplicate deployment template")
        source = source.replace("-- @CHAOS_DEPLOYMENT@",
                                watchface_file_digest() + "\n" +
                                (ROOT / "loader/watchface/deployment.lua").read_text("utf-8"))
    for key in ("presentation", "pages"):
        token = f"-- @CHAOS_{key.upper()}@"
        if source.count(token) != 1:
            raise ValueError(f"missing shared {key} marker")
        template = (ROOT / "loader/watchface" / f"{key}.lua").read_text("utf-8")
        if key == "pages":
            for part in ("PAGE", "SETTINGS"):
                start, end = f"-- @ART_{part}_BEGIN@\n", f"-- @ART_{part}_END@\n"
                if template.count(start) != 1 or template.count(end) != 1:
                    raise ValueError(f"Invalid {part} artwork markers")
                before, tail = template.split(start)
                default, after = tail.split(end)
                template = before + (default if artwork is None else artwork[part]) + after
        source = source.replace(token, template)
    # Only use the package directly on targets with a verified absolute path.
    direct = direct_asset_directory(device_id, firmware_version) is not None
    p67_v4_is_target = (device_id, firmware_version) == ("p67", "4.103.053")
    _p67_v4_source: str | None = None
    def _get_p67_v4() -> str:
        nonlocal _p67_v4_source
        if _p67_v4_source is None:
            _p67_v4_source = (ROOT / "loader/watchface/p67_v4.lua").read_text("utf-8")
        return _p67_v4_source
    def select_loader_path(match):
        compat, _, standard = match[1].partition("-- @CHAOS_DIRECT_043@\n")
        if direct:
            return standard
        # For p67-4.103.053 preview: replace the recovery placeholder with p67_v4.lua.
        if p67_v4_is_target and "-- @CHAOS_P67_V4_RECOVERY@" in compat:
            return _get_p67_v4()
        return compat

    source = re.sub(r"(?ms)^-- @CHAOS_COMPAT_BEGIN@\n(.*?)^-- @CHAOS_COMPAT_END@\n",
                    select_loader_path, source)
    if "@CHAOS_COMPAT_" in source or "@CHAOS_DIRECT_043@" in source:
        raise ValueError("unbalanced loader target markers")
    replacements = {
        '336, 480 -- @CHAOS_DISPLAY@': f"{width}, {height}",
        '"p67" -- @CHAOS_TARGET_DEVICE@': json.dumps(device_id),
        '"3.101.043" -- @CHAOS_TARGET_FIRMWARE@': json.dumps(firmware_version),
        'false -- @CHAOS_FILE_API@': watchface_helper("file_api"),
        marker: json.dumps(core_version),
    }
    if "-- @CHAOS_READ_TARGET@" in source:
        preview_only = not deployment and device_id == "p65"
        replacements["false -- @CHAOS_READ_TARGET@"] = (
            "false" if preview_only else render_firmware_check(device_id, firmware_version))
    for marker_name, component in {
        'CHAOS_LOG_VIEW': 'log_view',
        'CHAOS_STAGE_PROGRESS': 'stage_progress',
        'CHAOS_CONTROL_MOTION': 'control_motion',
        'CHAOS_CLICK': 'click',
    }.items():
        replacements[f'false -- @{marker_name}@'] = watchface_component(component)
    for token,value in replacements.items():
        if source.count(token)!=1: raise ValueError("invalid loader template marker")
        source=source.replace(token,value)
    return source


def direct_asset_directory(device_id: str, firmware_version: str, *, legacy=False) -> str | None:
    if (device_id, firmware_version) not in (("p67", "3.101.043"), ("p65", "3.100.031")):
        return None
    profile = tomllib.loads((FIRMWARES_DIR / f"{device_id}-{firmware_version}/profile.toml").read_text())
    face = profile["installer"].get("legacy_project_id") if legacy else profile["installer"]["watchface_id"]
    if legacy and face is None:
        return None
    if not re.fullmatch(r"[a-zA-Z]{12}|[0-9]{12}", face):
        raise ValueError("invalid installer directory")
    return f"/data/app/watchface/market/{face}/_lua/_Lua"


def render_loader(source: str, core_version: str, asset_dir: str, payloads: dict, *, device_id: str = "p67", firmware_version: str = "3.101.043", native_loader: bool = False, legacy_home: bool = False, bundled: tuple[str, ...] = (), resource_bytes: list[tuple[str, bytes]] | None = None, artwork: dict[str, str] | None = None) -> str:
    if source.count("false -- @CHAOS_READ_TARGET@") != 1:
        raise ValueError("missing or duplicate loader identity check")
    # The N67-only fallback must never ship in either P67 image.
    start, end = "-- @CHAOS_N67_COPY_BEGIN@", "-- @CHAOS_N67_COPY_END@"
    if source.count(start) != 1 or source.count(end) != 1 or source.index(start) >= source.index(end):
        raise ValueError("invalid N67 copy markers")
    before, block = source.split(start)
    fallback, after = block.split(end)
    source = before + (fallback if device_id == "n67" else "") + after
    # Only v4 uses the restricted watchface environment. Keep its compatibility
    # code out of the 3.101.043 and N67 installer binaries.
    start, end = "-- @CHAOS_P67_V4_BEGIN@", "-- @CHAOS_P67_V4_END@"
    if source.count(start) != 1 or source.count(end) != 1 or source.index(start) >= source.index(end):
        raise ValueError("invalid P67 v4 loader markers")
    before, block = source.split(start)
    _, after = block.split(end)
    if (device_id, firmware_version) == ("p67", "4.103.053"):
        source = before + (ROOT / "loader/watchface/p67_v4.lua").read_text("utf-8") + after
    else:
        source = before + after
    source = render_presentation(source, core_version, device_id, firmware_version, artwork=artwork)
    purge = "local purge_installation = nil"
    if (device_id, firmware_version) == ("p67", "3.101.043"):
        _, profile, _ = load_target_config(f"{device_id}-{firmware_version}")
        purge = (ROOT / "loader/watchface/purge.lua").read_text("utf-8")
        purge = purge.replace("@CHAOS_PURGE_AP@", profile["ap_sha256"])
    if source.count("-- @CHAOS_PURGE@") != 1:
        raise ValueError("missing or duplicate purge template")
    source = source.replace("-- @CHAOS_PURGE@", purge)
    asset_marker = 'false -- @CHAOS_ASSET_DIR@'
    if source.count(asset_marker) != 1 or not re.fullmatch(r"/data/chaos/assets/[0-9a-f]{64}", asset_dir):
        raise ValueError("invalid immutable asset directory or loader template")
    asset_dir = direct_asset_directory(device_id, firmware_version) or asset_dir
    legacy_dir = direct_asset_directory(device_id, firmware_version, legacy=True)
    required = set(core_resources(legacy_home, bundled, device_id=device_id))
    if native_loader:
        required.update(["chaos_core.n67b", "n67-stage1.bin", "n67_backend.bin"])
    # Staged N67 releases execute the bundle, never the insmod image.
    # Development packages can still carry the KO for diagnostics.
    if not native_loader or "chaos_core.bin" in payloads:
        required.add("chaos_core.bin")
    if set(payloads) != required:
        raise ValueError("incomplete payload checksums")
    rows=[]
    for name, data in sorted(payloads.items()):
        size, checksum=data["size"], data["adler32"]
        if type(size) is not int or size <= 0 or type(checksum) is not int or not 0 <= checksum <= 0xffffffff:
            raise ValueError("invalid payload checksum")
        rows.append(f'  [{json.dumps(name)}] = {{size = {size}, adler32 = {checksum}}},')
    assets = core_resources(legacy_home, bundled, device_id=device_id)
    # Only archives in the generated intake catalog have a second, mandatory
    # native verifier. Never defer a KO or an arbitrary presentation resource.
    native_checked = [
        f'PAYLOADS[{json.dumps(name)}].native_cube = true' for name in bundled
        if (device_id, firmware_version) == ("p67", "3.101.043")
        and re.fullmatch(r"cube-[a-z][a-z0-9_-]{0,30}\.bin", name)
    ]

    # Generate embedded resources with lazy loading to avoid memory exhaustion at startup
    # Resources are loaded on-demand via __index metamethod, not pre-loaded into memory
    embedded_resources = """local EMBEDDED_RESOURCES_DATA = {}
local function load_embedded_resource(name)
  if EMBEDDED_RESOURCES_DATA[name] then return EMBEDDED_RESOURCES_DATA[name] end
"""
    if resource_bytes:
        for name, body in resource_bytes:
            # Use string.char() with smaller chunks (200 bytes per call)
            # and table.concat() to avoid exceeding Lua's register limits
            chunks = []
            for i in range(0, len(body), 200):
                chunk = body[i:i+200]
                # Convert bytes to string.char() calls
                byte_list = ', '.join(str(b) for b in chunk)
                chunks.append(f"string.char({byte_list})")

            if chunks:
                # Use table.concat for safe concatenation
                if len(chunks) == 1:
                    resource_expr = chunks[0]
                else:
                    chunk_list = ', '.join(chunks)
                    resource_expr = f"table.concat({{{chunk_list}}})"

                # Generate case statement for lazy loading
                embedded_resources += f'  if name == {json.dumps(name)} then EMBEDDED_RESOURCES_DATA[name] = {resource_expr}; return EMBEDDED_RESOURCES_DATA[name] end\n'

    embedded_resources += """  return nil
end
local EMBEDDED_RESOURCES = setmetatable({}, {__index = function(t, k) return load_embedded_resource(k) end})
"""

    replacements = {
        'false -- @CHAOS_NATIVE_LOADER@': str(native_loader).lower(),
        asset_marker: json.dumps(asset_dir),
        'false -- @CHAOS_LEGACY_PROJECT@': json.dumps(legacy_dir or False),
        'false -- @CHAOS_CORE_ASSETS@': '{' + ', '.join(map(json.dumps, assets)) + '}',
        'false -- @CHAOS_PAYLOADS@': "{\n" + "\n".join(rows) + "\n}\n" + "\n".join(native_checked),
        '-- @CHAOS_EMBEDDED_RESOURCES@': embedded_resources,
    }
    for token,value in replacements.items():
        if source.count(token)!=1: raise ValueError("invalid loader template marker")
        source=source.replace(token,value)
    return source


def ensure_assets(regen: bool) -> list[dict]:
    """Make sure every device image exists; optionally re-derive them from design."""
    if not regen:
        return []
    if not DESIGN_DIR.exists():
        raise SystemExit(f"Error: --regen-assets needs {DESIGN_DIR}")

    from toolchain.assets import HOME_PAGES, LUA_PAGES, build_all
    from toolchain.imagegen import decode_for_verify, encode_png
    from PIL import Image

    results = build_all(DESIGN_DIR, ASSET_SRC, BUILD_DIR / "assets-work",
                        {**LUA_PAGES, **HOME_PAGES})

    # chaos_icon.bin is a checked-in brand asset (the old Chaos launcher icon).
    # It is deliberately NOT regenerated here: --regen-assets must not overwrite
    # a hand-tracked resource with a placeholder drawing.

    # Watchface-list thumbnail: the loader's own main page, straight back out of
    # the encoded bin so the preview cannot drift from what the device shows.
    rgba, w, h = decode_for_verify((ASSET_SRC / "loader_main.bin").read_bytes())
    Image.frombytes("RGBA", (w, h), rgba).save(ASSET_SRC / "preview.png")
    return results


def verify_assets() -> list[str]:
    missing = []
    for name in LOADER_RESOURCES + CORE_RESOURCES + [N67_NOTICE_ICON]:
        if not (ASSET_SRC / name).exists():
            missing.append(str(ASSET_SRC / name))
    return missing


def build_core_object(rust_target: str, asset_dir: str, bindings_dir: Path, ui_abi: str,
                      probe_specs: Path | None = None, cube_approvals: Path | None = None,
                      *, display: tuple[int, int], native_layout: str = "standard",
                      signed_updates: bool = False, legacy_dir: str | None = None) -> Path:
    kind = f"{cube_approvals.parent.name}-cargo" if cube_approvals else "probe-cargo"
    cargo_dir = bindings_dir.parent / kind
    environment = {**os.environ, "CHAOS_ASSET_DIR": asset_dir,
                   "CHAOS_LEGACY_PROJECT": legacy_dir or "",
                   "CHAOS_BINDINGS_DIR": str(bindings_dir), "CHAOS_UI_ABI": ui_abi,
                   "CARGO_TARGET_DIR": str(cargo_dir), "CHAOS_NATIVE_LAYOUT": native_layout}
    features = []
    if probe_specs is not None:
        features = ["--features", "p2-probe"]
        environment["CHAOS_P2_SPECS"] = str(probe_specs)
    elif cube_approvals is not None:
        features = ["--features", "signed-updates" if signed_updates else "cube-intake"]
        environment["CHAOS_CUBE_APPROVALS"] = str(cube_approvals)
    if display == (432, 514):
        features += ["--features", "display-432x514"]
    elif display != (336, 480):
        raise ValueError(f"Unsupported native display {display}")
    # With rustc 1.99.0 and -Oz the v4 empty-catalog reflow reads through an
    # uninitialized register. Keep this override local to Core. The stock
    # dispatcher regression in tests/run_p67_v4_core_ui.py exercises that path.
    codegen = ["-C", "opt-level=s"] if native_layout == "p67_v4" else []
    subprocess.run(
        [
            "cargo", "rustc", "-p", "chaos_core", "--release", "--locked", *features,
            "--target", rust_target,
            "--", "--emit=obj",
            "-C", "relocation-model=static",
            "-C", "force-unwind-tables=no",
            *codegen,
        ],
        cwd=ROOT, check=True, env=environment,
    )
    release_dir = cargo_dir / rust_target / "release"
    # Older Cargo writes rustc --emit=obj output to deps/. Newer nightly
    # toolchains keep it under build/chaos_core/<hash>/out/. Always select the
    # newest emitted object across both layouts so incremental rebuilds cannot
    # link an older cached object.
    objs = sorted(release_dir.rglob("chaos_core-*.o"),
                  key=lambda p: p.stat().st_mtime_ns, reverse=True)
    if not objs:
        raise SystemExit(f"Error: no chaos_core-*.o found under {release_dir}")
    return objs[0]


def link_module(raw_obj: Path, elf_out: Path, extra_objects: list[Path] = (), *,
                entry_symbol: str | None = None) -> None:
    ld_lld = shutil.which("ld.lld") or "/opt/homebrew/bin/ld.lld"
    subprocess.run(
        [ld_lld, "-r", *(["-e", entry_symbol] if entry_symbol else []), "-T", str(LINKER_SCRIPT), "-o", str(elf_out), str(raw_obj), *map(str,extra_objects)],
        check=True,
    )


def build_image_decoder(output: Path, *, wide: bool = False) -> Path:
    """Freestanding image viewer dependency, shared with the ARM Core tests."""
    subprocess.run(["clang", "--target=thumbv8m.main-none-eabi", "-mcpu=cortex-m33", "-mthumb",
                    "-mfloat-abi=soft", "-Oz", "-ffreestanding", "-fno-builtin", "-ffunction-sections",
                    "-fdata-sections", *(["-DCHAOS_DISPLAY_432X514"] if wide else []),
                    "-I", str(ROOT / "core/native/freestanding"), "-c",
                    str(ROOT / "core/native/image_decode.c"), "-o", str(output)], check=True)
    return output


def prepare_p2_probe(target_id: str, firmware: dict, rust_target: str, dist: Path,
                     approved: list[Path] | None = None) -> tuple[Path, dict]:
    from toolchain.business_module import MODULE_ID, build_module, official_module_ids
    from toolchain.module_package import unpack_package, validate_manifest

    built_in = official_module_ids(ROOT, target_id)
    if len(built_in) + len(approved or []) > 64:
        raise ValueError("The experimental Core supports at most 64 module approvals")
    if len(set(built_in)) != len(built_in) or any(not MODULE_ID.fullmatch(item) for item in built_in):
        raise ValueError("Invalid or duplicate official module ID")
    sources = []
    ids = set(built_in)
    for package in approved or []:
        metadata, image = unpack_package(package, firmware)
        if metadata["id"] in ids:
            raise ValueError(f"Duplicate approved module: {metadata['id']}")
        ids.add(metadata["id"])
        sources.append(({**metadata, "origin": "cube"}, image))

    variant = "p2-probe" if dist.name == "p2-probe" else "module-catalog"
    output = BUILD_DIR / target_id / variant / "approved.rs"
    output.parent.mkdir(parents=True, exist_ok=True)
    entries = []
    modules = []
    for module_id in built_in:
        report = build_module(ROOT, BUILD_DIR, DIST_DIR, firmware, rust_target, module_id)
        if report["source_dirty"] or report["source_commit"] != report["source_gitlink"]:
            raise ValueError(f"Core module catalog requires the clean, pinned {module_id} module commit")
        artifact = DIST_DIR / target_id / "modules" / module_id / report["artifact"]
        manifest = report["manifest"]
        sources.append(({
            "id": module_id,
            "name": manifest["name"],
            "version": manifest["version"],
            "author": manifest.get("author", ""),
            "sha256": report["sha256"],
            "sdk_abi": manifest["sdk_abi"],
            "source_commit": report["source_commit"],
            "origin": "official",
        }, artifact.read_bytes()))
    for metadata, image in sources:
        validate_manifest({**metadata,"target_id":target_id,"ap_sha256":firmware["ap_sha256"],
            "sdk_abi":2,"size_bytes":len(image)},firmware,image)
        module_id = metadata["id"]
        name = f"plugin/{module_id}/module.elf"
        artifact = dist / name
        artifact.parent.mkdir(parents=True, exist_ok=True)
        artifact.write_bytes(image)
        deployed = f"/data/chaos/{name}"
        inbox = deployed + ".incoming"
        size = len(image)
        digest = list(bytes.fromhex(metadata["sha256"]))
        def rust_text(value):
            return 'b"' + ''.join(chr(92)+'x'+format(byte,'02x') for byte in value.encode('utf-8')+bytes(1)) + '"'
        entries.append(f'    Approved {{ id: "{module_id}", version: b"v{metadata["version"]}\\0", title: {rust_text(metadata["name"])}, author: {rust_text(metadata.get("author") or "未提供")}, path: b"{deployed}\\0", '
                       f'package: b"/data/chaos/plugin/{module_id}/module.chaos-module\\0", '
                       f'inbox: b"{inbox}\\0", stage: b"{deployed}.stage\\0", '
                       f'name: b"chaos_p2_{module_id}\\0", length: {size}, digest: {digest} }},')
        modules.append({**metadata, "artifact": name, "path": deployed, "inbox": inbox, "size_bytes": size})
    catalog = f"chaos-core 2 {target_id} {firmware['ap_sha256']}\n"
    catalog += "".join(f"{module['id']} {module['sha256']}\n" for module in modules)
    output.write_text(
        f"const APPROVED: [Approved; {len(entries)}] = [\n" + "\n".join(entries) + "\n];\n"
        + f"const CATALOG_CONTENT: &[u8] = b{json.dumps(catalog)};\n",
        encoding="utf-8",
    )
    report = {
        "protocol": 2,
        "ap_sha256": firmware["ap_sha256"],
        "request": "/data/chaos/p2.request",
        "result": "/data/chaos/p2.result",
        "catalog": "/data/chaos/p2.catalog",
        "plugin_directory": "/data/chaos/plugin",
        "modules": modules,
        "loaded_on_device": False,
    }
    return output, report


def cube_resident_names(target_id: str, identifiers) -> dict[str, str]:
    # P65 .031 procfs formats each CSV row into 64 bytes (C4C4C86).
    # A longer name loses its newline and hides the following resident.
    # Only the NSH handle is shortened. CBR1, package IDs and paths stay intact.
    if target_id != "p65-3.100.031":
        return {key: f"chaos.cube.{key}" for key in identifiers}
    names = {key: "c" + hashlib.sha256(key.encode("ascii")).hexdigest()[:7]
             for key in identifiers}
    if len(set(names.values())) != len(names):
        raise ValueError("P65 Cube resident name collision")
    return names


def prepare_cube_intake(firmware: dict, dist: Path, approved: list[Path], *,
                        bundled: bool = False, catalog_only: bool = False,
                        full_installer: bool = False,
                        official_hashes: dict[str, str] | None = None
                        ) -> tuple[Path, dict, list[tuple[str, bytes]]]:
    from toolchain.cube_package import prepare_device_package
    from toolchain.detached_cube import RESERVED, approval

    if len(approved) > 64:
        raise ValueError("Cube intake supports up to 64 approved packages")
    sources = {}
    for path in approved:
        metadata, contents = prepare_device_package(path, firmware)
        identifier = metadata["id"]
        if identifier in RESERVED:
            raise ValueError(f"Reserved Cube cannot be bundled or approved by path: {identifier}")
        if identifier in sources:
            raise ValueError(f"Duplicate approved Cube package ID: {identifier}")
        sources[identifier] = (metadata, contents)
    variant = "cube-intake" if approved else "cube-base"
    if catalog_only:
        variant = "release-core"
    specs = BUILD_DIR / firmware["target_id"] / variant / "approved.rs"
    specs.parent.mkdir(parents=True, exist_ok=True)
    entries, packages, bundle_assets = [], [], []
    home = tomllib.loads((ROOT / "presentation/band/home.toml").read_text(encoding="utf-8"))["tools"]
    if (not isinstance(home, list) or not all(isinstance(key, str) and
            re.fullmatch(r"[a-z][a-z0-9_-]{0,30}", key) and key not in RESERVED for key in home)
            or len(set(home)) != len(home)):
        raise ValueError("Invalid default home tools")
    home_slots = {}
    migration_file = FIRMWARES_DIR / firmware["target_id"] / "legacy-settings.toml"
    migration = tomllib.loads(migration_file.read_text(encoding="utf-8")) if bundled and migration_file.is_file() else {}
    roles_file = migration_file.with_name("service-roles.toml")
    roles = tomllib.loads(roles_file.read_text(encoding="utf-8")) if bundled and roles_file.is_file() else {}
    if len(set(roles.values())) != len(roles) or any(type(v) is not int or not 1 <= v <= 9 for v in roles.values()):
        raise ValueError("Invalid target service roles")
    detached = []
    update_spec = ""
    pin = approval(migration_file.parent, firmware) if bundled else None
    if 4 in roles.values():
        raise ValueError("The detached role cannot be granted to bundled packages")
    if pin is not None:
        if len(sources) >= 64:
            raise ValueError("No room for the detached Cube approval")
        sources[pin["id"]] = (pin, None)
    resident_names = cube_resident_names(firmware["target_id"], sources)
    for identifier, (metadata, contents) in sources.items():
        base = f"/data/chaos/cube-{identifier}"
        module_data = f"/data/cube/{identifier}"
        deployment = metadata.get("deployment")
        suffix = ".n67b" if firmware.get("loader", {}).get("type") == "n67-staged-owned-buffer" else ".ko"
        signed_only = contents is None and metadata["version_code"] == 0
        if deployment is None and not signed_only:
            deployment = {"offset": metadata["module_offset"], "size_bytes": metadata["module_bytes"],
                          "sha256": metadata["module_sha256"]}
        paths = {
            "inbox": base + ".incoming",
            "claimed": base + ".claimed",
            "stage": module_data + "/package.stage",
            "published": module_data + "/package.cube",
            "module_stage": module_data + "/module" + suffix + ".stage",
            "module_path": module_data + "/" + ("legacy" if signed_only else deployment["sha256"]) + suffix,
            "status": module_data + "/state",
            "status_stage": module_data + "/state.stage",
            "load_request": base + ".load",
            "disable_request": base + ".stop",
            "load_result": module_data + "/load.state",
            "load_result_stage": module_data + "/load.state.stage",
            "data_directory": module_data,
            "settings_directory": module_data + "/settings",
            "enabled_path": module_data + "/enabled",
            "enabled_stage": module_data + "/enabled.stage",
        }
        rust_paths = ", ".join(f'{key}: b"{value}\\0"' for key, value in paths.items())
        artifact = f"{identifier}.cube"
        if contents is not None:
            (dist / artifact).write_bytes(contents)
        if signed_only:
            # No legacy bytes exist. Bind the initial journal to the catalog key.
            identity = list(bytes.fromhex(metadata["catalog_sha256"]))
            archive_spec = module_spec = f"Artifact {{ size: 0, digest: {identity} }}"
            offset = 0
        else:
            archive_digest = list(bytes.fromhex(metadata["package_sha256"]))
            module_digest = list(bytes.fromhex(deployment["sha256"]))
            archive_spec = f'Artifact {{ size: {metadata["size_bytes"]}, digest: {archive_digest} }}'
            module_spec = f'Artifact {{ size: {deployment["size_bytes"]}, digest: {module_digest} }}'
            offset = deployment["offset"]
        load_name = f'load_name: b"{resident_names[identifier]}\\0", ' if suffix == ".ko" else ""
        display_name = "".join(f"\\x{byte:02x}" for byte in metadata["name"].encode("utf-8"))
        display_version = "".join(f"\\x{byte:02x}" for byte in metadata.get("version", "").encode("utf-8"))
        # A bundled package ships inside the installer as an immutable asset, so
        # a fresh install can deploy and start it without a phone delivery.
        # The watchface container's resource layer only materializes .bin and
        # .lua entries on the filesystem; a .cube suffix is skipped during
        # extraction, so bundled archives must travel as .bin files.
        bundled_asset = f"cube-{identifier}.bin" if bundled and not catalog_only and contents is not None else None
        if bundled_asset:
            bundle_assets.append((bundled_asset, contents))
        # `nul` renders the two characters `\0` into the generated literal, so
        # the approved path ends with a real terminator on the device.
        nul = "\\0"
        bundle_field = (f'Some(|| crate::components::asset!("{bundled_asset}"))'
                        if bundled_asset else "None")
        legacy_names = migration.get(identifier, [])
        if isinstance(legacy_names, str):
            legacy_names = [legacy_names]
        if not isinstance(legacy_names, list) or len(legacy_names) > 8:
            raise ValueError(f"Invalid preference slots for {identifier}")
        slots = []
        for name in legacy_names:
            if not isinstance(name, str) or not re.fullmatch(r"[a-z0-9_-]{1,48}\.cfg", name):
                raise ValueError(f"Invalid legacy preference for {identifier}")
            slots.append(f'b"/data/chaos/{name}{nul}"')
        legacy = "&[" + ", ".join(slots) + "]"
        # A caller-supplied path can be bundled alongside the keyboard. Its
        # manifest ID alone must never grant a privileged native service.
        role = 4 if contents is None else 0
        source_digest = metadata.get("source_package_sha256", metadata.get("package_sha256"))
        if bundled and contents is not None and source_digest and (official_hashes or {}).get(identifier) == source_digest:
            role = roles.get(identifier, 0)
            if identifier in home:
                home_slots[identifier] = len(entries)
        entries.append(
            f"    ApprovedPackage {{ {rust_paths}, bundled: {bundle_field}, legacy: {legacy}, role: {role}, "
            f'archive: {archive_spec}, module: {module_spec}, module_offset: {offset}, '
            f'resources: {cube_resource_plan(module_data, metadata["resources"])}, '
            f'{load_name}id: b"{identifier}\\0", name: b"{display_name}\\0", version: b"{display_version}\\0" }},\n'
        )
        if contents is None:
            # Only targets with a historical deployment pin pre-signature bytes.
            # These fixed paths and the release key authorize future deliveries.
            updates = {key: module_data + "/" + name for key, name in (
                ("journal", "update.bin"), ("journal_stage", "update.stage"),
                ("a_cube", "a.cube"), ("a_image", "a" + suffix), ("b_cube", "b.cube"), ("b_image", "b" + suffix))}
            fields = ", ".join(f'{key}: b"{value}\\0"' for key, value in updates.items())
            update_spec = (
                "const UPDATE_POLICY: signature::Policy = signature::Policy { "
                f'key: {list(bytes.fromhex(metadata["update_public_key"]))}, '
                f'ap: {list(bytes.fromhex(metadata["ap_sha256"]))}, '
                f'target: b"{firmware["cube_target"]}", id: b"{identifier}", name: b"{display_name}", '
                f'baseline: {metadata["version_code"]} }};\n'
                f'const UPDATE_PATHS: updates::Paths = updates::Paths {{ {fields} }};\n'
            )
            detached.append({**metadata, **paths, "updates": updates, "bundled_asset": None, "default_enabled": False})
            continue
        packages.append({**metadata, **paths, "artifact": artifact,
                         "bundled_asset": bundled_asset, "default_enabled": bool(bundled_asset)})
    catalog = f"chaos-cube 1 {firmware['target_id']} {firmware['ap_sha256']}\n"
    catalog += "".join(f"{item['id']} {item['package_sha256']}\n" for item in packages)
    catalog += "".join(f"{item['id']} {item['catalog_sha256']}\n" for item in detached)
    default_tools = [key for key in home if key in home_slots]
    initial = ", ".join(str(home_slots[key]) for key in default_tools)
    routes = detached[0]["home_pages"] if detached else []
    record = detached[0]["settings_directory"] + "/local.bin" if detached else ""
    # Both Full and Little can have a Cube catalog. Full gets bundled archives;
    # Little gets the same startup page only when a delivered Cube is present.
    startup_progress = bool(entries)
    specs.write_text("const APPROVED_PACKAGES: [ApprovedPackage; "
                     f"{len(entries)}] = [\n" + "".join(entries) + "];\n"
                     + f"const STARTUP_PROGRESS: bool = {str(startup_progress).lower()};\n"
                     + f"const CATALOG: &[u8] = b{json.dumps(catalog)};\n"
                     + f'#[cfg(chaos_connect_plugin)] pub(crate) const CUBE_TARGET: &[u8] = b"{firmware["cube_target"]}";\n'
                     + f'#[cfg(chaos_connect_plugin)] pub(crate) const CUBE_AP: &[u8] = b"{firmware["ap_sha256"]}";\n'
                     + update_spec
                     + f'#[cfg(any(chaos_application_service, chaos_p65, chaos_n67))] pub(crate) const EXTENSION_RECORD: &[u8] = b"{record}\\0";\n'
                     + f"pub(crate) const EXTENSION_PAGES: &[u32] = &{routes};\n"
                     + f"pub(crate) const INITIAL_HOME_TOOLS: &[usize] = &[{initial}];\n", encoding="utf-8")
    return specs, {"operation": "stage-and-manage", "protocol": 1,
                   "catalog": "/data/chaos/cube.catalog", "status": "/data/chaos/cube.status",
                   "status_request": "/data/chaos/cube.status.request",
                   "status_reply": "/data/chaos/cube.status.reply",
                   "packages": packages, "detached": detached, "initial_home_tools": default_tools,
                   "startup_progress": startup_progress}, bundle_assets


def cube_resource_plan(data_directory: str, entries: list[dict]) -> str:
    staging = data_directory + "/.resources-stage"
    paths = {
        "live": data_directory + "/resources",
        "stage": staging,
        "previous": data_directory + "/.resources-previous",
        "trial": data_directory + "/.resources-trial",
        "trial_stage": data_directory + "/.resources-trial-stage",
    }
    plan = []
    for entry in entries:
        if any(len(component.encode("utf-8")) > 96 for component in entry["path"].split("/")):
            raise ValueError(f'Cube resource name exceeds the device directory record: {entry["path"]}')
        suffix = entry["path"].removeprefix("resources")
        path = "".join(f"\\x{byte:02x}" for byte in (staging + suffix).encode("utf-8"))
        source = "None"
        if "offset" in entry:
            digest = list(bytes.fromhex(entry["sha256"]))
            source = (f'Some(resources::ResourceSource {{ offset: {entry["offset"]}, artifact: '
                      f'Artifact {{ size: {entry["size_bytes"]}, digest: {digest} }} }})')
        plan.append(f'\n        resources::ResourceEntry {{ path: b"{path}\\0", source: {source} }},')
    fields = ", ".join(f'{key}: b"{value}\\0"' for key, value in paths.items())
    return f'ResourcePlan {{ {fields}, entries: &[{"".join(plan)}] }}'


def loader_resources(device_id: str) -> list[str]:
    return [name for name in LOADER_RESOURCES
            if device_id == "p67" or name != "loader_autostart.bin"]


def loader_boot_inject(device_id: str) -> str:
    """Return the boot-loading mechanism recorded in the Core build report."""
    return "loader-watchface" if device_id == "n67" else "none"


def prepare_target_assets(target_id: str, ui_abi: str, device_id: str,
                          *, dist: Path | None = None, legacy_home: bool = False,
                          preview: bool = False, compact_n67: bool = False,
                          bundled: tuple[tuple[str, bytes], ...] = ()) -> Path:
    if ui_abi not in ("lvgl8", "lvgl9"):
        raise ValueError("unsupported UI ABI")
    output = (DIST_DIR / target_id if dist is None else dist) / "assets"
    output.mkdir(parents=True, exist_ok=True)
    from toolchain.imagegen import compact_lvgl8, decode_for_verify, encode_lvgl8, encode_i8
    if compact_n67 and (target_id, device_id, ui_abi) != ("n67-3.1.190", "n67", "lvgl8"):
        raise ValueError("Indexed installer artwork requires N67 3.1.190")
    from toolchain.assets import transparent_home_header, without_autostart_row
    display = tomllib.loads((DEVICES_DIR / device_id / "device.toml").read_text())["display"]
    wide = (display["width"], display["height"]) == (432, 514)
    if wide and (legacy_home or ui_abi != "lvgl9"):
        raise ValueError("Wide display requires the LVGL9 component home")
    resources = loader_resources(device_id)
    if device_id != "p67" or preview:
        resources = [name for name in resources if name != "loader_autostart.bin"]
        (output / "loader_autostart.bin").unlink(missing_ok=True)
    if not legacy_home:
        (output / "home_content.bin").unlink(missing_ok=True)
    keyboard = {}
    if source := os.environ.get("CHAOS_KEYBOARD_SVG_DIR"):
        from toolchain.keyboard_assets import keyboard_exports
        keyboard = keyboard_exports(Path(source))
    # P65 still generates the shared header for its preview, but does not ship it.
    if device_id == "p65":
        resources.append("home_header.bin")
    for name in resources + core_resources(legacy_home, device_id=device_id):
        raw = keyboard[name] if name in keyboard else (ASSET_SRC / name).read_bytes()
        trim_settings = (device_id != "p67" or preview) and name == "loader_settings.bin"
        composite_header = not legacy_home and name == "home_header.bin"
        if ui_abi == "lvgl8" or trim_settings or composite_header:
            rgba, width, height = decode_for_verify(raw)
            if trim_settings:
                rgba, width, height = without_autostart_row(rgba, width, height)
            if composite_header:
                rgba = transparent_home_header(rgba, width, height)
            raw = encode_lvgl8(rgba, width, height) if ui_abi == "lvgl8" else encode_i8(rgba, width, height)[0]
            if compact_n67 and name not in resources:
                raw = compact_lvgl8(raw)
            if decode_for_verify(raw) != (rgba, width, height):
                raise ValueError(f"Image round trip failed: {name}")
        if wide:
            from toolchain.wide_display import reflow
            raw = reflow(name, raw)
        (output / name).write_bytes(raw)
    # Only this generated asset namespace belongs to the bundler. Retire old
    # .cube copies and disappeared modules when reusing an output directory.
    bundled_names = {name for name, _ in bundled}
    for item in output.glob("cube-*"):
        if (item.name not in bundled_names and item.is_file()
                and re.fullmatch(r"cube-[a-z][a-z0-9_-]{0,30}\.(?:bin|cube)", item.name)):
            item.unlink()
    # Approved packages travel verbatim; they are already device-ready archives.
    for name, body in bundled:
        if name == "purchase_qr.bin" and ui_abi == "lvgl8":
            image = decode_for_verify(body)
            body = encode_lvgl8(*image)
            if compact_n67:
                body = compact_lvgl8(body)
                if decode_for_verify(body) != image:
                    raise ValueError("Purchase image round trip failed")
        (output / name).write_bytes(body)
    return output


def build_target(target_id: str, regen_assets: bool, core_only: bool = False,
                 p2_probe: bool = False, approved_modules: list[Path] | None = None,
                 approved_cubes: list[Path] | None = None, bundle_cubes: bool = False,
                 official_hashes: dict[str, str] | None = None,
                 output_dir: Path | None = None, catalog_only: bool = False) -> None:
    dev_profile, fw_profile, symbols = load_target_config(target_id)
    rust_target = dev_profile["cpu"]["rust_target"]

    print(f"[build] Target: {target_id} ({dev_profile['device_name']}, {rust_target})")

    asset_stats = ensure_assets(regen_assets)
    for s in asset_stats:
        print(f"[assets] {s['name']:20s} {s['width']}x{s['height']:<4d} "
              f"colors={s['colors']:<4d} bin={s['bytes']:<7d} ratio={s['ratio']}")

    missing = verify_assets()
    if missing:
        raise SystemExit(
            "Error: missing device images:\n  " + "\n  ".join(missing)
            + "\nRun with --regen-assets (needs design/Chaos/) or restore the bins."
        )

    bindings_dir = BUILD_DIR / target_id / "bindings"
    bindings_dir.mkdir(parents=True, exist_ok=True)
    generate_bindings(symbols, target_id, bindings_dir / "symbols.rs")
    generate_identity(dev_profile, fw_profile, bindings_dir / "identity.rs")

    dist_target = DIST_DIR / target_id
    if p2_probe:
        dist_target /= "p2-probe"
    elif approved_cubes:
        dist_target /= "cube-intake"
    if output_dir is not None:
        dist_target = output_dir
    dist_target.mkdir(parents=True, exist_ok=True)
    (BUILD_DIR / target_id).mkdir(parents=True, exist_ok=True)

    probe_specs = None
    probe_report = None
    cube_approvals = None
    cube_report = None
    bundle_assets = []
    if p2_probe:
        probe_specs, probe_report = prepare_p2_probe(
            target_id, fw_profile, rust_target, dist_target, approved_modules
        )
    else:
        cube_approvals, cube_report, bundle_assets = prepare_cube_intake(
            fw_profile, dist_target, approved_cubes or [], bundled=bundle_cubes,
            catalog_only=catalog_only, official_hashes=official_hashes,
            full_installer=output_dir is not None and bundle_cubes and not catalog_only,
        )
    ui_abi = fw_profile["ui_abi"]
    if cube_report and cube_report["detached"]:
        bundle_assets.append(("purchase_qr.bin", (ASSET_SRC / "purchase_qr.bin").read_bytes()))
    bundled_names = tuple(name for name, _ in bundle_assets)
    compact_n67 = target_id == "n67-3.1.190" and output_dir is not None and bundle_cubes and not p2_probe
    assets_out = prepare_target_assets(target_id, ui_abi, dev_profile["device_id"], dist=dist_target,
                                       compact_n67=compact_n67,
                                       legacy_home=p2_probe, bundled=tuple(bundle_assets))
    asset_dir = core_asset_directory(target_id, assets_out, legacy_home=p2_probe, bundled=bundled_names)
    display = dev_profile["display"]
    runtime_dir = direct_asset_directory(dev_profile["device_id"], fw_profile["firmware_version"]) or asset_dir
    raw_obj = build_core_object(rust_target, runtime_dir, bindings_dir, ui_abi, probe_specs, cube_approvals,
                                legacy_dir=direct_asset_directory(dev_profile["device_id"], fw_profile["firmware_version"], legacy=True),
                                display=(display["width"], display["height"]),
                                signed_updates=bool(cube_report and cube_report["detached"]),
                                native_layout=fw_profile.get("native_layout", "standard"))
    elf_out = dist_target / "chaos_core.elf"
    ko_out = dist_target / "chaos_core.ko"
    extra_objects = []
    if cube_approvals is not None:
        extra_objects.append(build_image_decoder(cube_approvals.parent / "image_decode.o",
                                                  wide=display["width"] == 432))
    module_specs = probe_specs or cube_approvals
    if module_specs is not None and fw_profile["loader"]["type"] == "n67-staged-owned-buffer":
        relocator = module_specs.parent / "bundle.o"
        clang = "/opt/homebrew/opt/llvm/bin/clang" if Path("/opt/homebrew/opt/llvm/bin/clang").exists() else "clang"
        subprocess.run([clang,"--target=armv8m.main-none-eabi","-mcpu=cortex-m33","-mthumb",
            "-mfloat-abi=soft","-Oz","-ffreestanding","-fno-builtin","-ffunction-sections",
            "-c",str(ROOT/"loader/n67/bundle.c"),"-o",str(relocator)],check=True)
        extra_objects.append(relocator)
    explicit = fw_profile["loader"].get("constructor_discovery") == "elf_entry"
    entry = "chaos_core_init" if explicit else None
    link_module(raw_obj, elf_out, extra_objects, entry_symbol=entry)

    from toolchain.elf_postprocess import validate_and_postprocess

    if target_id == "p67-3.101.043":
        from toolchain.core_branches import resolve_core
        ko_report = resolve_core(elf_out, ko_out, shutil.which("ld.lld") or "/opt/homebrew/bin/ld.lld")
    else:
        ko_report = validate_and_postprocess(elf_out, ko_out, entry_symbol=entry)
    print(f"[build] Generated {ko_out.name} ({ko_report['size_bytes']} bytes, "
          f"{ko_report['sections']} sections)")

    report = {
        "core_asset_directory": runtime_dir,
        "autostart_registration": "rc.d" if dev_profile["device_id"] == "p67" else "unsupported",
        # N67 replaces the unavailable rc.d hook with an opt-in loader-watchface boot injection.
        "loader_boot_inject": loader_boot_inject(dev_profile["device_id"]),
        "persistent_autoload_verified": fw_profile["loader"]["persistent_autoload"],
        "core_version":tomllib.loads((ROOT/"core/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"],
        "target_id": target_id,
        "device_id": dev_profile["device_id"],
        "firmware_version": fw_profile["firmware_version"],
        "firmware_ap_sha256": fw_profile["ap_sha256"],
        "runtime_identity": "version-and-build" if fw_profile["boot_identity"].get("match_build", True) else "version-only",
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "source_dirty": bool(subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=no"], cwd=ROOT, text=True).strip()),
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "rust_target": rust_target,
        "elf": {"path": str(elf_out.relative_to(ROOT)), "sha256": sha256_file(elf_out)},
        "ko": {"path": str(ko_out.relative_to(ROOT)), "sha256": sha256_file(ko_out), **ko_report},
    }
    if regen_assets:
        report["assets_regenerated"] = True
    report["plugin_management_enabled"] = p2_probe
    report["business_module_runtime"] = "legacy-probe" if p2_probe else "cube"
    if probe_report is not None:
        report["module_delivery"] = probe_report
        report["p2_probe"] = probe_report
    if cube_report is not None:
        report["cube_intake"] = cube_report
    report_path = dist_target / "build-report.json"
    if core_only:
        report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(f"[build] Report: {report_path.relative_to(ROOT)}")
        return

    # Copy the resources the loader ships and the core reads.
    resource_bytes = [(name, (assets_out / name).read_bytes())
                      for name in loader_resources(dev_profile["device_id"])
                      + core_resources(p2_probe, bundled_names, device_id=dev_profile["device_id"])]

    native_loader = fw_profile["loader"]["type"] == "n67-staged-owned-buffer"
    if native_loader:
        from toolchain.n67_loader import build_bundle, build_runtime
        bundle, bundle_report = build_bundle(elf_out.read_bytes(), "chaos_n67_load")
        runtime, runtime_report = build_runtime(BUILD_DIR / target_id / "loader")
        runtime["chaos_core.n67b"] = bundle
        for name, body in runtime.items():
            (assets_out / name).write_bytes(body)
            resource_bytes.append((name, body))
        report["native_loader"] = {"bundle":bundle_report,"runtime":runtime_report}

    loader_src = ROOT / "loader" / "watchface" / "loader.lua"
    loader_out = dist_target / "loader.lua"
    core_body = ko_out.read_bytes()
    # P65 and P67 extract every asset as a file. Duplicating those bytes as Lua
    # instructions keeps several MiB of script data alive at activation and
    # leaves no contiguous buffer for the 336x480 compositor.
    # N67 release packages also carry every asset as a file. Don't duplicate
    # those same bytes in the Lua source as thousands of string.char calls.
    embedded_res = [] if compact_n67 or dev_profile["device_id"] in ("p65", "p67") else [
        (n, b) for n, b in resource_bytes if n not in LOADER_RESOURCES and len(b) <= 65536]
    print(f"[build] Embedding {len(embedded_res)} resources:")
    for name, body in embedded_res:
        print(f"  - {name} ({len(body)} bytes)")
    # Loader-visible page images travel under their bare names (the script reads
    # them through SCRIPT_PATH); core assets are deployed to /data/chaos/assets.
    pages = [(n, b) for n, b in resource_bytes if n in LOADER_RESOURCES]
    runtime_assets = [(n, b) for n, b in resource_bytes if n not in LOADER_RESOURCES]
    artwork = None
    if compact_n67:
        from toolchain.n67_artwork import compose
        artwork, pages = compose(dict(pages))
        for name, body in pages:
            (assets_out / name).write_bytes(body)
        resource_bytes = pages + runtime_assets
    if not (native_loader and compact_n67):
        runtime_assets.append(("chaos_core.bin", core_body))
    loader_text = render_loader(
        loader_src.read_text(encoding="utf-8"), report["core_version"], asset_dir,
        {name: {"size": len(body), "adler32": zlib.adler32(body)}
         for name, body in runtime_assets},
        device_id=dev_profile["device_id"], firmware_version=fw_profile["firmware_version"],
        native_loader=native_loader, legacy_home=p2_probe, bundled=bundled_names,
        resource_bytes=embedded_res, artwork=artwork,
    )
    loader_out.write_text(loader_text, encoding="utf-8")
    package_resources = pages + runtime_assets
    if cube_approvals is not None:
        # The linked image decoder ships under its own MIT notice.
        package_resources.append(("stb-image.LICENSE.txt", (ROOT/"third_party/stb/LICENSE").read_bytes()))
    if cube_report and cube_report["detached"]:
        notices = b"\n".join(name.encode() + b"\n" + (ROOT / "third_party" / name / "LICENSE").read_bytes()
                             for name in ("ed25519-dalek", "curve25519-dalek", "subtle"))
        package_resources.append(("crypto.LICENSE.txt", notices))

    from installer.package import build_installer_package
    from toolchain.preview import write_preview

    # The preview slot is a decoded image, not a file: encode the loader's own
    # first page into it so the watchface list shows what actually runs.
    preview_path = dist_target / "preview.bin"
    preview_source = assets_out if display["width"] == 432 else ASSET_SRC
    preview_stats = write_preview(preview_source / "loader_main.bin", preview_path)

    installer_out = dist_target / "chaos-installer.bin"
    installer_profile = fw_profile
    if output_dir is not None and bundle_cubes:
        edition = "Little" if catalog_only else "Full"
        installer = dict(fw_profile["installer"])
        installer["watchface_title"] = f"Chaos {edition} {target_id}"
        installer_profile = {**fw_profile, "installer": installer}
        report["edition"] = edition
    build_installer_package(
        target_id=target_id,
        fw_profile=installer_profile,
        loader_path=loader_out,
        resources=package_resources,
        out_path=installer_out,
        entry_name="loader.lua",
        preview_blob=preview_path.read_bytes(),
    )

    # Full editor project next to the container, so what ships is inspectable
    # and re-exportable. Written under dist/, never into loader/watchface/ —
    # that directory holds the editor's own export and must stay untouched.
    from toolchain.watchface_project import build_project, copy_assets
    project_root = dist_target / "watchface"
    bare_assets = [(name.rsplit("/", 1)[-1], data) for name, data in package_resources]
    copy_assets(project_root, loader_out, "loader.lua", bare_assets)
    project_stats = build_project(
        project_root,
        title=installer_profile["installer"]["watchface_title"],
        pkg=installer_profile["installer"]["watchface_id"],
        device_type=dev_profile["device_id"].upper(),
        version=report["core_version"],
        width=display["width"],
        height=display["height"],
        lua_name="loader.lua",
        assets=bare_assets,
        resource_bin=installer_out.read_bytes(),
        preview_png=ASSET_SRC / "preview.png"
        if (ASSET_SRC / "preview.png").exists() else None,
    )

    report.update({
        "project": project_stats,
        "loader": {"path": str(loader_out.relative_to(ROOT)), "sha256": sha256_file(loader_out)},
        "installer": {
            "path": str(installer_out.relative_to(ROOT)),
            "watchface_id": fw_profile["installer"]["watchface_id"],
            "container_version": fw_profile["installer"]["container_version"],
            "sha256": sha256_file(installer_out),
            "size_bytes": installer_out.stat().st_size,
        },
        "preview": preview_stats,
        "assets": [
            {"name": n, "sha256": sha256_file(assets_out / n),
             "size_bytes": (assets_out / n).stat().st_size}
            for n, _ in resource_bytes
        ],
    })
    report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"[build] Report: {report_path.relative_to(ROOT)}")
    print(f"[build] Installer: {installer_out.name} "
          f"({report['installer']['size_bytes']} bytes)")


def main() -> None:
    parser = argparse.ArgumentParser(description="Chaos unified build tool")
    selection = parser.add_mutually_exclusive_group(required=True)
    selection.add_argument("--list-targets", action="store_true", help="List available targets")
    selection.add_argument("--target", type=str, help="Target ID (e.g. p67-3.101.043)")
    selection.add_argument("--all", action="store_true",
                           help="Build installer packages for all registered targets")
    parser.add_argument("--core", action="store_true",
                        help="Build only the core module (skips the installer package)")
    parser.add_argument("--manual-core", type=Path, metavar="FULL_OTA",
                        help="Build and test the RW6 manual Core installer against the exact full OTA")
    parser.add_argument("--ui-baseline", type=Path, metavar="FULL_OTA",
                        help="Build a UI-only Lua watchface for an exact target from a verified full OTA")
    parser.add_argument("--module", metavar="ID", help="Build one independent P2 module for ABI testing")
    parser.add_argument("--module-path", type=Path, metavar="REPOSITORY",
                        help="Build and package an external plugin Git repository without adding a submodule")
    parser.add_argument("--p2-probe", action="store_true",
                        help="Build the legacy Core plug-in probe in an isolated test directory")
    parser.add_argument("--approve-module", type=Path, action="append", default=[], metavar="PACKAGE",
                        help="Pin a reviewed .chaos-module package in the selected target's Core catalog")
    parser.add_argument("--check-cube", type=Path, metavar="PACKAGE",
                        help="Check a native .cube package against one Core target")
    parser.add_argument("--approve-cube", type=Path, nargs="?", const=Path("all"), action="append", default=[], metavar="PACKAGE|all",
                        help="Pin a Cube package, or use all (default if omitted) to build every supported official Cube submodule")
    parser.add_argument("--clean", action="store_true", help="Remove build/dist for the target")
    parser.add_argument("--regen-assets", action="store_true",
                        help="Re-derive device images from design/Chaos/ before building")
    parser.add_argument("action", nargs="?", choices=["release"])
    parser.add_argument("--release", action="store_true", help="Publish Little and Full installers and official Cubes")
    args = parser.parse_args()

    if args.release or args.action:
        if not (args.target or args.all) or any((args.core, args.module, args.module_path,
                args.manual_core, args.ui_baseline, args.approve_module, args.approve_cube,
                args.check_cube, args.clean, args.regen_assets, args.p2_probe)):
            parser.error("release requires --target or --all without other build modes")

    if args.manual_core is not None:
        if not args.target or args.ui_baseline is not None or any((
                args.core, args.module, args.module_path, args.clean, args.approve_module,
                args.approve_cube, args.check_cube, args.regen_assets, args.p2_probe)):
            parser.error("--manual-core requires --target only")
        from toolchain.manual_core import build_manual
        try:
            print("[manual]", build_manual(sys.modules[__name__], args.target, args.manual_core))
        except (OSError, ValueError, KeyError, ImportError, subprocess.CalledProcessError) as exc:
            parser.error(str(exc))
        return

    if args.ui_baseline is not None:
        if not args.target or any((args.core, args.module, args.module_path, args.clean,
                                   args.approve_module, args.approve_cube, args.check_cube,
                                   args.regen_assets, args.p2_probe)):
            parser.error("--ui-baseline requires --target only")
        try:
            if args.target in discover_targets(pending=True) or args.target == "p65-3.100.031":
                from toolchain.installer_preview import build_preview
                result = build_preview(ROOT, args.target, args.ui_baseline,
                                       render_presentation, prepare_target_assets)
            elif args.target in {p.parent.name for p in FIRMWARES_DIR.glob("*/ui.toml")}:
                from toolchain.band_ui import build
                result = build(ROOT, args.target, args.ui_baseline)
            else:
                parser.error("unknown UI baseline target")
            print("[UI]", result)
        except (OSError, ValueError, KeyError, ImportError) as exc:
            parser.error(str(exc))
        return

    if args.check_cube is not None:
        if (args.target is None or args.core or args.clean or args.module is not None
                or args.module_path is not None or args.regen_assets or args.p2_probe or args.approve_module
                or args.approve_cube):
            parser.error("--check-cube requires a separate invocation with one --target")
        if args.target not in discover_targets():
            parser.error(f"unknown target '{args.target}'")
        from toolchain.cube_package import inspect_package
        try:
            _, firmware, _ = load_target_config(args.target)
            report = inspect_package(args.check_cube, firmware)
        except (OSError, ValueError) as exc:
            parser.error(str(exc))
        print(json.dumps(report, ensure_ascii=False, indent=2))
        return

    approve_all = Path("all") in args.approve_cube
    cube_paths = [path for path in args.approve_cube if path != Path("all")]
    if args.approve_cube.count(Path("all")) > 1:
        parser.error("--approve-cube all may only be specified once")
    if args.approve_cube and (args.module is not None or args.module_path is not None
                             or args.p2_probe or args.approve_module or args.clean
                             or (args.target is None and not (args.all and approve_all))):
        parser.error("--approve-cube requires a normal Core build; use --all --approve-cube all for every target")
    if args.all and cube_paths:
        parser.error("Explicit --approve-cube packages require one --target; packages cannot be reused across firmware targets")

    if args.list_targets:
        for t in discover_targets():
            print(t)
        for t in discover_targets(pending=True):
            profile = tomllib.loads((FIRMWARES_DIR / t / "profile.toml").read_text())
            mode = "manual Core via --manual-core, full native ABI pending" if "manual" in profile.get("loader", {}) else "native ABI pending"
            print(f"{t} ({mode})")
        return

    available = discover_targets()
    # Validate before cleanup: joining an arbitrary --target such as ../keep
    # must never turn a target-specific clean into deletion outside its output.
    if args.target and args.target not in available:
        if args.target in discover_targets(pending=True):
            parser.error(f"{args.target} native ABI verification incomplete")
        parser.error(f"unknown target '{args.target}'")
    targets = available if args.all else [args.target]
    if not targets:
        parser.error("no registered targets found")

    if args.p2_probe and args.target is None:
        parser.error("--p2-probe requires one explicit --target")
    if args.approve_module and (args.target is None or args.module or args.module_path or args.clean):
        parser.error("--approve-module requires a Core build with one explicit --target")
    if args.approve_module and not args.p2_probe:
        parser.error("--approve-module is only available with the legacy --p2-probe")
    if args.module_path is not None:
        if args.target is None or args.module or args.core or args.clean or args.regen_assets or args.p2_probe:
            parser.error("--module-path requires a separate invocation with one --target")
        from toolchain.business_module import build_external
        device, firmware, _ = load_target_config(args.target)
        try:
            build_external(ROOT,args.module_path,firmware,device['cpu']['rust_target'])
        except (OSError,ValueError,KeyError,subprocess.CalledProcessError) as exc:
            parser.error(str(exc))
        return
    if args.module is not None:
        if args.target is None or args.core or args.clean or args.regen_assets or args.p2_probe:
            parser.error("--module requires a separate invocation with --target")
        from toolchain.business_module import build_module
        device, firmware, _ = load_target_config(args.target)
        try:
            build_module(ROOT, BUILD_DIR, DIST_DIR, firmware, device["cpu"]["rust_target"], args.module)
        except ValueError as exc:
            parser.error(str(exc))
        return

    for target in targets:
        if args.release or args.action:
            from toolchain.release import build_release
            try:
                print("[release]", build_release(sys.modules[__name__], target))
            except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as exc:
                parser.error(str(exc))
            continue
        if args.clean:
            for d in (BUILD_DIR / target, DIST_DIR / target, DIST_DIR / "release" / target):
                if d.exists():
                    shutil.rmtree(d)
                    print(f"[clean] Removed {d}")
            if not args.core:
                continue

        options = {}
        if args.p2_probe:
            options["p2_probe"] = True
        if args.approve_module:
            options["approved_modules"] = args.approve_module
        try:
            if approve_all:
                from toolchain.cube_modules import build_all
                _, firmware, symbols = load_target_config(target)
                options["official_hashes"] = {}
                options["approved_cubes"] = build_all(ROOT, BUILD_DIR, DIST_DIR, firmware, symbols,
                                                       approved_hashes=options["official_hashes"]) + cube_paths
                options["bundle_cubes"] = True
            elif not args.p2_probe:
                from toolchain.cube_modules import build_all
                _, firmware, symbols = load_target_config(target)
                options["official_hashes"] = {}
                required = build_all(ROOT, BUILD_DIR, DIST_DIR, firmware, symbols, only={"keyboard"},
                                     approved_hashes=options["official_hashes"])
                options["approved_cubes"] = required + cube_paths
                options["bundle_cubes"] = True
            build_target(target, args.regen_assets, core_only=args.core, **options)
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as exc:
            parser.error(str(exc))


if __name__ == "__main__":
    main()
