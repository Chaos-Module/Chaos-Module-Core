"""Link the production Cube host for an isolated ARM CPU, with no device entry or KO."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

from elftools.elf.elffile import ELFFile
from p67_v4_firmware import FW, ROOT, inputs

sys.path.insert(0, str(ROOT))
import build

BASE, WINDOW = 0x10000000, 0x100000


class Core:
    """One immutable test image can initialize several independent firmware models."""

    def __init__(self, ap):
        device, profile, symbols = inputs(ap)
        self.sections = {}
        with tempfile.TemporaryDirectory(prefix="p67-v4-core-") as tmp:
            work = Path(tmp)
            bindings = work / "bindings"
            bindings.mkdir()
            build.generate_bindings(symbols, FW.name, bindings / "symbols.rs")
            build.generate_identity(device, profile, bindings / "identity.rs")
            with patch.object(build, "BUILD_DIR", work), patch.dict(os.environ, CARGO_NET_OFFLINE="true"):
                approvals, plan, assets = build.prepare_cube_intake(profile, work, [])
                assert not plan["packages"] and not assets
                display = device["display"]
                obj = build.build_core_object(
                    device["cpu"]["rust_target"], "/data/chaos/assets/test", bindings, profile["ui_abi"],
                    cube_approvals=approvals, display=(display["width"], display["height"]),
                    native_layout=profile["native_layout"])
            decoder = build.build_image_decoder(work / "decoder.o")
            layout = work / "model.ld"
            layout.write_text(f"""SECTIONS {{
              . = 0x{BASE:x};
              .text : {{ *(.text*) }}
              .rodata : {{ *(.rodata*) }}
              .data : {{ *(.data*) }}
              .bss : {{ *(.bss*) *(COMMON) }}
              /DISCARD/ : {{ *(.init_array*) *(.ARM.exidx*) *(.ARM.extab*) }}
            }}""")
            output = work / "model.elf"
            subprocess.run(["ld.lld", "--entry=0", "-u", "chaos_core_init", "--gc-sections",
                            "--no-undefined", "-T", layout, "-o", output, obj, decoder], check=True)
            with output.open("rb") as stream:
                elf = ELFFile(stream)
                assert elf["e_machine"] == "EM_ARM" and elf["e_type"] == "ET_EXEC" and not elf["e_entry"]
                assert elf.elfclass == 32 and elf.little_endian and not elf["e_flags"] & 0x400
                symbols = elf.get_section_by_name(".symtab")
                assert not any(s.name and s["st_shndx"] == "SHN_UNDEF" for s in symbols.iter_symbols())
                init, = symbols.get_symbol_by_name("chaos_core_init")
                self.init = init["st_value"]
                text = elf.get_section_by_name(".text")
                self.code = range(text["sh_addr"], text["sh_addr"] + text["sh_size"])
                assert self.init & 1 and self.init in self.code
                for section in elf.iter_sections():
                    assert section["sh_type"] not in ("SHT_REL", "SHT_RELA", "SHT_INIT_ARRAY")
                    if section["sh_flags"] & 2 and section["sh_size"]:
                        start, size = section["sh_addr"], section["sh_size"]
                        assert BASE <= start <= BASE + WINDOW - size
                        assert start not in self.sections
                        self.sections[start] = section.data()

    def attach(self, m):
        m.cpu.mem_map(BASE, WINDOW)
        for start, data in self.sections.items():
            m.cpu.mem_write(start, data)
