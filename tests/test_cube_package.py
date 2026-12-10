"""Native Cube preflight with an independently compiled ARM constructor."""

import hashlib
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib
import unittest
import zipfile

from toolchain.cube_package import inspect_package


ROOT = Path(__file__).resolve().parents[1]
P67 = "p67-3.101.043"


class CubePackageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory(prefix="chaos-cube-package-")
        cls.addClassCleanup(temporary.cleanup)
        cls.root = Path(temporary.name)
        cls.elf_path = cls.root / "sample.ko"
        source = cls.root / "sample.c"
        source.write_text(
            "volatile unsigned seen;\n"
            "__attribute__((constructor, used)) static void entry(void) { seen = 1; }\n",
            encoding="ascii",
        )
        clang, lld = shutil.which("clang"), shutil.which("ld.lld")
        if not clang or not lld:
            raise RuntimeError("clang and ld.lld are required for the Cube ELF test")
        target_object = cls.root / "sample.o"
        subprocess.run(
            [clang, "--target=thumbv8m.main-none-eabi", "-mcpu=cortex-m33", "-mthumb",
             "-mfloat-abi=soft", "-Oz", "-ffreestanding", "-fno-builtin",
             "-c", str(source), "-o", str(target_object)],
            check=True,
        )
        subprocess.run([lld, "-r", "-o", str(cls.elf_path), str(target_object)], check=True)
        cls.firmware = tomllib.loads(
            (ROOT / "firmwares" / P67 / "profile.toml").read_text(encoding="utf-8")
        )

    def test_authoring_embeds_license_resources_with_manifest_digest(self):
        from toolchain.cube_authoring import package
        output=self.root/'licenses.cube'
        icon=struct.pack('<IHHI',0x1019,90,90,360)+bytes(90*90*4)
        metadata={'id':'licenses','name':'License fixture','version':'1.0.0','version_code':1}
        sources={'resources/licenses/NOTICE':b'Copyright fixture\n','resources/licenses/LICENSE':b'License fixture\n'}
        package(output,metadata,self.firmware,self.elf_path.read_bytes(),icon,resources=sources)
        report=inspect_package(output,self.firmware)
        self.assertEqual(report['resource_entries'],2)
        with zipfile.ZipFile(output) as archive:
            for name,body in sources.items():self.assertEqual(archive.read(name),body)
        with self.assertRaises(ValueError):
            package(output,metadata,self.firmware,self.elf_path.read_bytes(),icon,resources={'../NOTICE':b'bad'})

    def package(self, *, resources=(), bad_digest=False, ap=None,
                compression=zipfile.ZIP_STORED, module=None):
        if module is None:
            module = self.elf_path.read_bytes()
        icon = struct.pack("<IHHI", 0x1019, 90, 90, 360) + bytes(90 * 90 * 4)
        fields = [
            struct.pack("<4sHHII", b"CBM1", 1, 1, 4, 1),
            bytes.fromhex(ap or self.firmware["ap_sha256"]),
            b"sample-cube".ljust(32, b"\0"),
            "示例模块".encode("utf-8").ljust(64, b"\0"),
            b"0.4.0".ljust(16, b"\0"),
            self.firmware["cube_target"].encode("ascii").ljust(32, b"\0"),
            hashlib.sha256(module + (b"!" if bad_digest else b"")).digest(),
            hashlib.sha256(icon).digest(),
        ]
        if resources:
            digest = hashlib.sha256()
            for name, data in resources:
                name = name.filename if isinstance(name, zipfile.ZipInfo) else name
                raw_name = name.encode("utf-8")
                digest.update(struct.pack("<H", len(raw_name)) + raw_name)
                digest.update(struct.pack("<I", len(data)) + data)
            fields.append(digest.digest())
        path = self.root / "sample.cube"
        with zipfile.ZipFile(path, "w", compression=compression) as archive:
            archive.writestr("manifest.cbm", b"".join(fields))
            archive.writestr("icon.bin", icon)
            archive.writestr("module.ko", module)
            archive.writestr("manifest.json", '{"id":"ignored-by-design"}')
            for name, data in resources:
                archive.writestr(name, data)
        return path

    def test_valid_elf_and_resources(self):
        for resources in (
            (),
            (("resources/", b""), ("resources/空/", b""), ("resources/笔记.txt", b"note")),
        ):
            with self.subTest(resources=resources):
                path = self.package(resources=resources)
                report = inspect_package(path, self.firmware)
                self.assertEqual(report["id"], "sample-cube")
                self.assertEqual(report["version_code"], 4)
                self.assertEqual(report["name"], "示例模块")
                self.assertEqual(report["resource_entries"], len(resources))
                contents = path.read_bytes()
                self.assertEqual(report["package_sha256"], hashlib.sha256(contents).hexdigest())
                start = report["module_offset"]
                end = start + report["module_bytes"]
                self.assertEqual(contents[start:end], self.elf_path.read_bytes())

    def test_rejects_wrong_ap_and_inconsistent_sha_even_when_zip_crc_is_valid(self):
        with self.assertRaisesRegex(ValueError, "fingerprint"):
            inspect_package(self.package(ap="11" * 32), self.firmware)
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            inspect_package(self.package(bad_digest=True), self.firmware)
        wrong_target = {"target_id": "n67-3.1.190"}
        with self.assertRaisesRegex(ValueError, "not enabled"):
            inspect_package(self.package(), wrong_target)

    def test_rejects_unexpected_container_data_and_unsafe_resource_entries(self):
        path = self.package()
        path.write_bytes(path.read_bytes() + b"tail")
        with self.assertRaisesRegex(ValueError, "end record"):
            inspect_package(path, self.firmware)
        with self.assertRaisesRegex(ValueError, "ZIP entry"):
            inspect_package(self.package(compression=zipfile.ZIP_DEFLATED), self.firmware)
        with self.assertRaisesRegex(ValueError, "Unsafe"):
            inspect_package(self.package(resources=(("resources/../item", b""),)), self.firmware)
        link = zipfile.ZipInfo("resources/link")
        link.create_system = 3
        link.external_attr = 0o120777 << 16
        with self.assertRaisesRegex(ValueError, "entry type"):
            inspect_package(self.package(resources=((link, b"file"),)), self.firmware)

    def test_rejects_crc_failure_before_native_image_is_read(self):
        path = self.package()
        with zipfile.ZipFile(path) as archive:
            icon_header = archive.getinfo("icon.bin").header_offset
        body = bytearray(path.read_bytes())
        body[icon_header + 30 + len("icon.bin") + 12] ^= 1
        path.write_bytes(body)
        with self.assertRaisesRegex(ValueError, "CRC"):
            inspect_package(path, self.firmware)

    def test_resource_deployment_plan_includes_implicit_parents_and_exact_spans(self):
        path = self.package(resources=(
            ("resources/a/b/note.txt", b"note"),
            ("resources/empty/", b""),
            ("resources/zero.txt", b""),
        ))
        report = inspect_package(path, self.firmware)
        contents = path.read_bytes()
        self.assertEqual(report["resource_entries"], 3)
        self.assertEqual([entry["path"] for entry in report["resources"]], [
            "resources", "resources/a", "resources/a/b", "resources/a/b/note.txt",
            "resources/empty", "resources/zero.txt",
        ])
        expected_files = {"resources/a/b/note.txt": b"note", "resources/zero.txt": b""}
        for entry in report["resources"]:
            if entry["path"] not in expected_files:
                self.assertEqual(set(entry), {"path"})
                continue
            expected = expected_files[entry["path"]]
            offset, size = entry["offset"], entry["size_bytes"]
            self.assertEqual(contents[offset:offset + size], expected)
            self.assertEqual(size, len(expected))
            self.assertEqual(entry["sha256"], hashlib.sha256(expected).hexdigest())

    def test_rejects_invalid_arm_layout_even_with_matching_manifest_hash(self):
        module = bytearray(self.elf_path.read_bytes())
        flags, = struct.unpack_from("<I", module, 36)
        struct.pack_into("<I", module, 36, flags | 0x400)
        with self.assertRaisesRegex(ValueError, "ARM ELF header"):
            inspect_package(self.package(module=module), self.firmware)


if __name__ == "__main__":
    unittest.main()
