"""Link a small subset of production Rust into the test CPU only, without a KO."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

from elftools.elf.elffile import ELFFile
from p67_v4_firmware import FW, ROOT

sys.path.insert(0, str(ROOT))
from build import generate_bindings, generate_identity


def load_probe(m, source, entries, *, shared_ui=False, shared_sdk=False, platform_extra="", platform_modules=()):
    """Generate bindings from the same exact AP and resolve the requested probes."""
    with tempfile.TemporaryDirectory(prefix="p67-v4-probe-") as tmp:
        out = Path(tmp)
        symbols = [s for path in sorted((FW / "symbols").glob("*.toml"))
                   for s in tomllib.loads(path.read_text())["symbol"]]
        assert len(symbols) == len(m.symbols)
        assert {s["name"]: s["address"] for s in symbols} == m.symbols
        generate_bindings(symbols, FW.name, out / "generated_symbols.rs")
        generate_identity(tomllib.loads((ROOT / "devices/p67/device.toml").read_text()),
                          tomllib.loads((FW / "profile.toml").read_text()), out / "generated_identity.rs")
        (out / "platform").mkdir()
        for path in ("platform.rs", "platform/identity.rs", "platform/events.rs"):
            shutil.copyfile(ROOT / "core/src" / path, out / path)
        # File modules with nested children must retain their real relative
        # paths, including target-specific child modules selected by cfg.
        for name in platform_modules:
            assert name.isidentifier()
            module = Path("platform") / name
            shutil.copyfile(ROOT / "core/src" / module.with_suffix(".rs"), out / module.with_suffix(".rs"))
            if (ROOT / "core/src" / module).is_dir():
                shutil.copytree(ROOT / "core/src" / module, out / module)
            platform_extra += f"\npub mod {name};"
        if platform_extra:
            with (out / "platform.rs").open("a") as platform:
                platform.write("\n" + platform_extra)
        (out / "probe.rs").write_text('''#![no_std]
#![no_main]
#![allow(dead_code)]
mod generated_symbols;
mod generated_identity;
mod platform;
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop { core::hint::spin_loop(); } }
''' + source.replace("@CORE@", (ROOT / "core/src").as_posix()))
        (out / "probe.ld").write_text("""
SECTIONS {
  . = 0x10000000;
  .text : { *(.text*) }
  .rodata : { *(.rodata*) }
  .data : { *(.data*) }
  .bss : { *(.bss*) }
}
""")
        binary = out / "probe.elf"
        rust = ["rustc", "--edition=2021", "--target", "thumbv8m.main-none-eabi",
                "-C", "panic=abort", "-C", "opt-level=s", "-C", "relocation-model=static"]
        libraries = []
        if shared_sdk:
            sdk = out / "libchaos_sdk.rlib"
            subprocess.run([*rust, "--crate-name=chaos_sdk", "--crate-type=rlib",
                            ROOT / "sdk/src/lib.rs", "-o", sdk], cwd=ROOT, check=True)
            libraries.extend(["--extern", f"chaos_sdk={sdk}"])
        if shared_ui:
            ui = out / "libchaos_ui.rlib"
            subprocess.run([*rust, "--crate-name=chaos_ui", "--crate-type=rlib",
                            ROOT / "modules/Chaos-UI-Components/src/lib.rs", "-o", ui],
                           cwd=ROOT, check=True)
            libraries.extend(["--extern", f"chaos_ui={ui}"])
        subprocess.run([
            *rust, "--cfg", "chaos_p67_v4", *libraries,
            "-C", f"link-arg=-T{out / 'probe.ld'}", "-C", f"link-arg=--entry={entries[0]}",
            *(f"-Clink-arg=--undefined={entry}" for entry in entries), out / "probe.rs", "-o", binary,
        ], cwd=ROOT, check=True, env={**os.environ, "CHAOS_ASSET_DIR": "/data/chaos/assets/test"})
        m.cpu.mem_map(0x10000000, 0x100000)
        with binary.open("rb") as stream:
            elf = ELFFile(stream)
            for section in elf.iter_sections():
                if section["sh_flags"] & 2 and section["sh_size"]:
                    address = section["sh_addr"]
                    assert 0x10000000 <= address <= 0x10100000 - section["sh_size"]
                    m.cpu.mem_write(address, section.data())
            functions = {s.name: s["st_value"] for s in elf.get_section_by_name(".symtab").iter_symbols()
                         if s.name in entries and s["st_info"]["type"] == "STT_FUNC"}
            assert functions.keys() == set(entries)
            return functions
