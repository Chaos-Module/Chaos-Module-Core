"""Cross-compile all pinned P67 business sources and validate their ARM descriptors.

The fixed addresses here exist only inside the test CPU. There is no device
constructor, loader, approved package, installation or change to native_ready.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

from elftools.elf.elffile import ELFFile
from p67_v4_firmware import Firmware, FW, ROOT
from p67_business_host import BusinessHost
from p67_v4_rust import load_probe
from toolchain.cube_authoring import compile_sources
from toolchain.cube_modules import discover, git, pinned
from toolchain.cube_package import ALLOWED_RELOCS

BASELINE = "p67-3.101.043"
BASE, WINDOW, NAME = 0x11000000, 0x100000, 0x20009000
PROBE = """
#[path = "@CORE@/cube_abi.rs"] mod cube_abi;
#[no_mangle]
pub unsafe extern "C" fn check(start: usize, size: usize, descriptor: usize, len: usize) -> u32 {
    if !platform::identity::boot_target_matches() { return 0; }
    let id = core::slice::from_raw_parts(0x20009000 as *const u8, len);
    let Some(r) = cube_abi::read_descriptor(start, size, descriptor, id) else { return 0; };
    1 + r.pages.map_or(0, |p| p.count)
}
"""


def inventory():
    old, _ = discover(ROOT, BASELINE)
    new, skipped = discover(ROOT, FW.name)
    left = {m["metadata"]["id"]: m["revision"] for m in old}
    right = {m["metadata"]["id"]: m["revision"] for m in new}
    # Only 3.101.043 has the verified local application service. Keep strict
    # parity for every other gitlink, including the exact source revision.
    assert left.pop("application_management")
    assert left and left == right, (left.keys() - right.keys(), right.keys() - left.keys())
    excluded, = [item for item in skipped if "id" in item]
    assert excluded["id"] == "application_management" and excluded["supported_targets"] == [BASELINE]
    assert not {"health_data_edit", "feature_pack"}.intersection(right)
    assert not (FW / "feature-pack.json").exists()
    for name in ("service-roles.toml", "legacy-settings.toml", "capabilities.toml"):
        def read(folder):
            data = tomllib.loads((folder / name).read_text())
            if name == "capabilities.toml":
                assert data.pop("target_id") == folder.name
            else:
                if name == "service-roles.toml" and folder.name == BASELINE:
                    assert data.pop("application_management") == 6
                assert data.keys() <= right.keys()
            return data
        assert read(FW) == read(FW.parent / BASELINE), name
    return new


def link(module, work):
    files = compile_sources(module["source"], work, module["rust_model"])
    script = work / "business.ld"
    script.write_text(f"""SECTIONS {{
        . = 0x{BASE:x};
        .text : {{ *(.text*) }}
        .rodata : {{ *(.rodata*) }}
        .data : {{ *(.data*) }}
        .bss : {{ *(.bss*) *(COMMON) }}
        /DISCARD/ : {{ *(.ARM.exidx*) *(.ARM.extab*) }}
    }}""")
    binary = work / "business.elf"
    linker = shutil.which("ld.lld") or "ld.lld"
    flags = [linker, "--gc-sections", "-u", "cube_plugin", "-T", script]
    relocatable = work / "business.o"
    subprocess.run([*flags, "-r", "-o", relocatable, *files], check=True)
    kinds = set()
    with relocatable.open("rb") as stream:
        elf = ELFFile(stream)
        assert elf["e_machine"] == "EM_ARM" and elf["e_type"] == "ET_REL"
        assert elf.elfclass == 32 and elf.little_endian and not elf["e_flags"] & 0x400
        for section in elf.iter_sections():
            assert section["sh_type"] not in ("SHT_RELA", "SHT_INIT_ARRAY")
            if section["sh_type"] == "SHT_REL":
                target = elf.get_section(section["sh_info"])
                for item in section.iter_relocations():
                    kinds.add(item["r_info_type"])
                    assert item["r_offset"] + 4 <= target["sh_size"]
        assert kinds and kinds <= ALLOWED_RELOCS, kinds
    subprocess.run([*flags, "--entry=0", "--no-undefined", "-o", binary, *files], check=True)
    return binary, sorted(kinds)


def descriptor(m, entry, binary, identifier, host):
    end = BASE
    m.cpu.mem_map(BASE, WINDOW)
    try:
        with binary.open("rb") as stream:
            elf = ELFFile(stream)
            symbols = elf.get_section_by_name(".symtab")
            plugin, = symbols.get_symbol_by_name("cube_plugin")
            assert plugin["st_size"] == 40 and plugin["st_info"]["type"] == "STT_OBJECT"
            assert not symbols.get_symbol_by_name("chaos_cube_entry") and not elf["e_entry"]
            assert not any(s.name and s["st_shndx"] == "SHN_UNDEF" for s in symbols.iter_symbols())
            for section in elf.iter_sections():
                if section["sh_flags"] & 2 and section["sh_size"]:
                    addr, size = section["sh_addr"], section["sh_size"]
                    assert BASE <= addr <= BASE + WINDOW - size
                    m.cpu.mem_write(addr, section.data())
                    end = max(end, addr + size)
            text = elf.get_section_by_name(".text")
            desc = plugin["st_value"]
            for off in (20, 24, 28, 32, 36):
                ptr = m.word(desc + off)
                if ptr:
                    assert ptr & 1 and text["sh_addr"] < ptr < text["sh_addr"] + text["sh_size"]
        name = identifier.encode("ascii") + b"\0"
        m.cpu.mem_write(NAME, name)
        args = (BASE, end - BASE, desc, len(name))
        count = m.call(entry, *args)
        assert count and count - 1 == (m.word(desc + 16) & 0x3FFFFFFF)
        m.cpu.mem_write(NAME, b"!")
        assert not m.call(entry, *args)
        m.cpu.mem_write(NAME, name)
        assert not m.call(entry, BASE, desc + 39 - BASE, desc, len(name))
        old = m.word(desc + 20)
        m.put(desc + 20, old & ~1)
        assert not m.call(entry, *args)
        m.put(desc + 20, old)
        code = range(text["sh_addr"], text["sh_addr"] + text["sh_size"])
        return count - 1, host.exercise(identifier, desc, count - 1, code)
    finally:
        m.cpu.mem_unmap(BASE, WINDOW)


def verify(ap):
    m = Firmware(ap)
    profile = tomllib.loads((FW / "profile.toml").read_text())
    assert profile["native_layout"] == "p67_v4" and profile["module_abi"] == 1
    modules = inventory()
    entry = load_probe(m, PROBE, ["check"], shared_sdk=True)["check"]
    result = []
    host = BusinessHost(m)
    for module in modules:
        identifier = module["metadata"]["id"]
        with tempfile.TemporaryDirectory(prefix="p67-v4-abi-") as tmp:
            binary, relocations = link(module, Path(tmp))
            pages, lifecycle = descriptor(m, entry, binary, identifier, host)
            pinned(module["repository"], module["revision"])
            result.append(dict(id=identifier, gitlink=module["revision"], pages=pages, lifecycle=lifecycle,
                               relocations=relocations, test_elf_sha256=hashlib.sha256(binary.read_bytes()).hexdigest()))
        print(f"{identifier}: ABI 1, {len(lifecycle['rendered'])}/{pages} pages, "
              f"{lifecycle['cycles']} cycles, {module['revision'][:10]}", flush=True)
    assert inventory() == modules
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    args = parser.parse_args()
    ap = args.ap.read_bytes()
    revision = git(ROOT, "rev-parse", "HEAD")
    modules = verify(ap)
    assert revision == git(ROOT, "rev-parse", "HEAD"), "Core changed during the test"
    dest = ROOT / "build" / FW.name / "host-checks" / "business-abi.json"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(dict(target=FW.name, baseline=BASELINE, ap_sha256=hashlib.sha256(ap).hexdigest(),
        source_commit=revision, source_dirty=bool(git(ROOT, "status", "--porcelain")),
        test="ARM business callbacks with modeled SDK services", deployed=False, modules=modules), indent=2, ensure_ascii=False) + "\n")
    rendered = sum(len(m["lifecycle"]["rendered"]) for m in modules)
    pages = sum(m["pages"] for m in modules)
    print(f"Verified {len(modules)} pinned P67 modules and {rendered}/{pages} pages in the ARM model. Report at {dest}")
