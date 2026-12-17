# SPDX-License-Identifier: Apache-2.0
"""The signing profile needs no private checkout, key or release artifacts."""
import io
from pathlib import Path
import struct
import subprocess
import tempfile
import tomllib
import unittest
from zipfile import ZipFile

from toolchain.cube_authoring import package
from toolchain.cube_package import inspect_package
from toolchain.signed_cube import COMMENT, create_key, fingerprint, public_key, sign, verify


class SignedCube(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        root = Path(directory.name)
        cls.key = root / "test.pem"
        cls.public = create_key(cls.key)
        cls.fw = tomllib.loads((Path(__file__).resolve().parents[1] /
                                "firmwares/p67-3.101.043/profile.toml").read_text())
        cls.policy = dict(id="test_fixture", name="样本", target_id=cls.fw["target_id"],
                          ap_sha256=cls.fw["ap_sha256"], version_code=2, update_public_key=cls.public)
        src, obj = root / "sample.c", root / "sample.o"
        src.write_text("volatile int n; __attribute__((constructor)) static void init(void){n=1;}")
        subprocess.run(["clang", "--target=thumbv8m.main-none-eabi", "-mfloat-abi=soft",
                        "-ffreestanding", "-c", src, "-o", obj], check=True)
        subprocess.run(["ld.lld", "-r", "-o", root / "sample.ko", obj], check=True)
        cls.path = root / "sample.cube"
        package(cls.path, dict(id=cls.policy["id"], name=cls.policy["name"], version="0.2.0",
                               version_code=3), cls.fw, (root / "sample.ko").read_bytes(),
                struct.pack("<IHHI", 0x1019, 90, 90, 360) + bytes(90 * 90 * 4))
        cls.plain = cls.path.read_bytes()
        cls.settings = dict(host_min_size=252, pages=[1, 7, 255])
        cls.report, cls.signed = sign(cls.plain, cls.fw, cls.policy, cls.key, **cls.settings)

    def test_archive_and_identity(self):
        self.assertEqual(verify(self.signed, self.fw, self.policy), self.report)
        self.assertEqual(self.report["home_pages"], [1, 7, 255])
        self.assertEqual(self.report["host_min_size"], 252)
        self.assertEqual(self.report["catalog_sha256"], fingerprint(self.public))
        self.assertEqual(sign(self.plain, self.fw, self.policy, self.key, **self.settings)[1], self.signed)
        with ZipFile(io.BytesIO(self.signed)) as z:
            self.assertEqual(len(z.comment), COMMENT)
            self.assertIsNone(z.testzip())
        path = self.path.with_name("signed.cube")
        path.write_bytes(self.signed)
        with self.assertRaises(ValueError):
            inspect_package(path, self.fw)  # never an ordinary allowlist entry

    def test_every_signed_region_and_length(self):
        for p in (0, 42 + 8, 42 + 16, 42 + 144, 1234, self.report["module_offset"] + 10,
                  -COMMENT - 3, -COMMENT - 1, -COMMENT, -COMMENT + 20, -COMMENT + 32, -70, -1):
            bad = bytearray(self.signed)
            bad[p] ^= 1
            with self.subTest(offset=p), self.assertRaises(ValueError):
                verify(bytes(bad), self.fw, self.policy)
        for data in (self.plain, self.signed[:-1], self.signed + b"\0"):
            with self.assertRaises(ValueError):
                verify(data, self.fw, self.policy)

    def test_policy_and_key_substitution(self):
        other = self.key.with_name("wrong.pem")
        wrong = create_key(other)
        for field, value in (("id", "another"), ("target_id", "other"), ("version_code", 3),
                             ("update_public_key", wrong), ("ap_sha256", "33" * 32)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                verify(self.signed, self.fw, {**self.policy, field: value})
        for pages in ([], [True], [0], [1, 1], [256], list(range(1, 18))):
            with self.assertRaises(ValueError):
                sign(self.plain, self.fw, self.policy, self.key, host_min_size=252, pages=pages)
        with self.assertRaises(ValueError):
            sign(self.plain, self.fw, self.policy, other, **self.settings)
        with self.assertRaises(FileExistsError):
            create_key(self.key)
        self.assertEqual(public_key(self.key), self.public)
        other.chmod(0o644)
        with self.assertRaises(ValueError):
            public_key(other)
        with self.assertRaises(FileNotFoundError):
            sign(self.plain, self.fw, self.policy, self.key.with_name("missing.pem"), **self.settings)
