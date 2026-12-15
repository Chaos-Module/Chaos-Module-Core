"""Validate exact P67 theme entry points and application metadata on either AP."""
import hashlib
from pathlib import Path
import sys
import tomllib


def check(ap):
    root = Path(__file__).resolve().parents[1] / "firmwares"
    digest = hashlib.sha256(ap).hexdigest()
    for version in ("3.101.043", "4.103.053"):
        fw = root / f"p67-{version}"
        if tomllib.loads((fw / "profile.toml").read_text())["ap_sha256"] == digest:
            break
    else:
        raise ValueError("P67 AP identity mismatch")
    table = tomllib.loads((fw / "symbols/theme.toml").read_text())
    assert table["target_id"] == fw.name
    symbols = {s["name"]: s["address"] for s in table["symbol"]}

    def literal(offset):
        return int.from_bytes(ap[offset:offset + 4], "little")

    if version == "3.101.043":
        signatures = {
            "type_register": "034680b50a46044900af0968",
            "type_open": "2de9f04304460d46164685b0",
            "type_close": "b0b582b002af98b10e4b0446",
            "theme_refresh": "2de9f04383b0054602af3e48",
            "theme_app_id": "2de9f041144c00af23685bb1",
        }
        manager_refs = (0x7A0394, 0x7A0474)
        assert literal(0x453CC8) == symbols["theme_registry"]
        assert ap.startswith(bytes.fromhex("c268e260"), 0x453BF8)
    else:
        signatures = {
            "type_register": "034680b40a46054900af0968c8691946",
            "type_open": "2de9f04304460d46164685b0dff8b480",
            "type_close": "b0b582b002afa0b10f4b0446984218d0",
            "theme_refresh": "80b4084b00af1b683bb1014603f17000",
        }
        manager_refs = (0x2D0AE4, 0x2D0BC8, 0x2D0C18)
        assert literal(0x606F08) == symbols["theme_registry"]
        assert ap.startswith(bytes.fromhex("03690546e360"), 0x606E94)  # source +16 -> +12
        assert ap.startswith(bytes.fromhex("30212046"), 0x2CFBEC)
        assert ap.startswith(bytes.fromhex("282104f10c00"), 0x2CFBF4)
        assert ap.startswith(bytes.fromhex("082104f11800"), 0x2CFBFE)
        # Registration and lookup both use this callback. Event user data is a u16 ID.
        assert literal(0x60A170) == literal(0x60BC00) == 0x0C6C9979
        assert ap.startswith(bytes.fromhex("33880422"), 0x609FE0)
        assert ap.startswith(bytes.fromhex("8388002b"), 0x60BBF0)

    for name, signature in signatures.items():
        entry = symbols[name]
        assert entry & 1 and ap.startswith(bytes.fromhex(signature), entry - 1 - 0x0C0C0000), name
    for offset in manager_refs:
        assert literal(offset) == symbols["type_manager"]
    print(f"{fw.name} verified type factory, wrapper release, registry and launcher identity")


if __name__ == "__main__":
    check(Path(sys.argv[1]).read_bytes())
