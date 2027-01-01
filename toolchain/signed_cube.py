# SPDX-License-Identifier: Apache-2.0
"""Sign and verify the resource-free, detached Cube delivery profile.

The ZIP comment is exactly 144 bytes. Its first 80 bytes are the Ed25519
message. Its last 64 are the signature. The SHA-256 covers every preceding
byte, including the EOCD with its final comment length. Ordinary Cube ZIPs
continue to require a zero-length comment.
"""
from hashlib import sha256
from io import BytesIO
from zipfile import ZipFile, ZipInfo
import os
from pathlib import Path
import re
import stat
import struct
import subprocess
import tempfile

from toolchain.cube_package import MAX_PACKAGE, N67_PLAN, _inspect_contents

DOMAIN = b"Chaos/Cube/Ed/v1"
MESSAGE = struct.Struct("<16sIIII16s32s")
COMMENT = MESSAGE.size + 64
SPKI = bytes.fromhex("302a300506032b6570032100")  # RFC 8410 Ed25519 SubjectPublicKeyInfo
MODULE_OFFSET = 30 + 12 + 256 + 30 + 8 + (12 + 90 * 90 * 4) + 30 + 9


def fingerprint(public_hex):
    return sha256(DOMAIN + bytes.fromhex(public_hex)).hexdigest()


def _openssl(*args, output=subprocess.PIPE):
    try:
        return subprocess.run(["openssl", *args], stdin=subprocess.DEVNULL, stdout=output,
                              stderr=subprocess.PIPE, check=True).stdout
    except (FileNotFoundError, subprocess.CalledProcessError) as exc:
        raise ValueError(f"Ed25519 {args[0]} failed (OpenSSL 3+ required)") from exc


def public_key(key: Path):
    info = key.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise ValueError("Signing key must be an owner-only regular file")
    der = _openssl("pkey", "-in", key, "-passin", "pass:", "-pubout", "-outform", "DER")
    if len(der) != len(SPKI) + 32 or not der.startswith(SPKI):
        raise ValueError("An Ed25519 signing key is required")
    return der[len(SPKI):].hex()


def create_key(key: Path):
    """Explicit one-time setup. Never rotate or overwrite a key during a build."""
    key.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    fd = os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        with os.fdopen(fd, "wb") as output:
            _openssl("genpkey", "-algorithm", "ED25519", output=output)
            os.fsync(output.fileno())
        return public_key(key)
    except BaseException:
        key.unlink()
        raise


def _message(data, firmware, policy, host_min_size, pages):
    if not 22 <= len(data) <= MAX_PACKAGE - COMMENT or data[-2:] != b"\0\0":
        raise ValueError("Invalid detached Cube size or ZIP comment")
    report, plan = _inspect_contents(data, firmware)
    offset, length = MODULE_OFFSET, report["module_bytes"]
    if plan is not None:
        # The same ELF and derived image are both authenticated. The device
        # extracts only the bounded, target-validated image after the ELF.
        deployed = report.get("deployment")
        if (not deployed or deployed["offset"] != MODULE_OFFSET + length + 30 + len(N67_PLAN)
                or data[-14:-10] != b"\x05\0\x05\0"):
            raise ValueError("Invalid detached N67 image layout")
        offset, length = deployed["offset"], deployed["size_bytes"]
    if (report["resources"] or report["module_offset"] != MODULE_OFFSET
            or data[30:42] != b"manifest.cbm" or data[42:46] != b"CBM1"
            or data[MODULE_OFFSET - 9:MODULE_OFFSET] != b"module.ko"
            or report["core_target"] != policy["target_id"] or report["ap_sha256"] != policy["ap_sha256"]
            or report["id"] != policy["id"] or report["name"] != policy["name"]
            or report["version_code"] <= policy["version_code"]
            or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", report["version"])):
        raise ValueError("Detached Cube identity, layout or version mismatch")
    if (type(host_min_size) is not int or not 20 <= host_min_size <= 0xffffffff or host_min_size % 4
            or not isinstance(pages, list) or not 1 <= len(pages) <= 16
            or any(type(p) is not int or not 1 <= p <= 255 for p in pages) or len(set(pages)) != len(pages)):
        raise ValueError("Invalid detached Cube host size or home pages")
    prefix = data[:-2] + struct.pack("<H", COMMENT)
    message = MESSAGE.pack(DOMAIN, len(prefix) + COMMENT, host_min_size, offset,
                           length, bytes(pages), sha256(prefix).digest())
    return report, prefix, message


def sign(data, firmware, policy, key: Path, *, host_min_size, pages):
    if public_key(key) != policy["update_public_key"]:
        raise ValueError("Signing key does not match this target's update policy")
    if firmware.get("loader", {}).get("type") == "n67-staged-owned-buffer":
        report, plan = _inspect_contents(data, firmware)
        if plan is None or "deployment" in report or report["resources"]:
            raise ValueError("Expected a resource-free N67 source archive")
        output = BytesIO()
        with ZipFile(BytesIO(data)) as source, ZipFile(output, "w") as dest:
            for entry in source.infolist():
                dest.writestr(ZipInfo(entry.filename), source.read(entry))
                if entry.filename == "module.ko":
                    dest.writestr(ZipInfo(N67_PLAN), plan)
        data = output.getvalue()
    _, prefix, message = _message(data, firmware, policy, host_min_size, pages)
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / "message"
        source.write_bytes(message)
        sig = _openssl("pkeyutl", "-sign", "-rawin", "-inkey", key, "-passin", "pass:", "-in", source)
    result = prefix + message + sig
    return verify(result, firmware, policy), result


def verify(data, firmware, policy):
    if (not COMMENT + 22 <= len(data) <= MAX_PACKAGE
            or data[-COMMENT - 2:-COMMENT] != struct.pack("<H", COMMENT)):
        raise ValueError("Missing detached Cube signature")
    message, signature = data[-COMMENT:-64], data[-64:]
    _, _, minimum, _, _, pages, _ = MESSAGE.unpack(message)
    pages = list(pages.rstrip(b"\0"))
    report, _, expected = _message(data[:-COMMENT - 2] + b"\0\0", firmware, policy, minimum, pages)
    if message != expected:
        raise ValueError("Detached Cube signature metadata mismatch")
    public_hex = policy["update_public_key"]
    with tempfile.TemporaryDirectory() as tmp:
        public, source, sig = (Path(tmp) / name for name in ("key.der", "message", "signature"))
        public.write_bytes(SPKI + bytes.fromhex(public_hex))
        source.write_bytes(message)
        sig.write_bytes(signature)
        _openssl("pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER", "-inkey", public,
                 "-in", source, "-sigfile", sig)
    return dict(report, package_sha256=sha256(data).hexdigest(), size_bytes=len(data),
                home_pages=pages, host_min_size=minimum, catalog_sha256=fingerprint(public_hex))
