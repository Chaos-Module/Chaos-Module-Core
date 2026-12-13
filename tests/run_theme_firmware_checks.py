"""Check target identity and bound native UI entry instructions, without a device."""
import hashlib,sys,tomllib
from pathlib import Path

fw=Path(__file__).resolve().parents[1]/"firmwares/p67-3.101.043"
ap=Path(sys.argv[1]).read_bytes()
assert hashlib.sha256(ap).hexdigest()==tomllib.loads((fw/"profile.toml").read_text())["ap_sha256"]
symbols={s["name"]:s["address"] for s in tomllib.loads((fw/"symbols/theme.toml").read_text())["symbol"]}
def blob(addr,n):
    offset=addr-0xc0c0000
    return ap[offset:offset+n]
for name,signature in {
 "type_register":"034680b50a46044900af0968","type_open":"2de9f04304460d46164685b0",
 "type_close":"b0b582b002af98b10e4b0446","theme_refresh":"2de9f04383b0054602af3e48",
 "theme_app_id":"2de9f041144c00af23685bb1",
}.items():
    assert symbols[name]&1 and blob(symbols[name]-1,12)==bytes.fromhex(signature)
for literal in [0xc860394,0xc860474]:
    assert int.from_bytes(blob(literal,4),"little")==symbols["type_manager"]
assert int.from_bytes(blob(0xc513cc8,4),"little")==symbols["theme_registry"]
assert blob(0xc513bf8,4)==bytes.fromhex("c268e260")
print("P67 043: exact AP digest, type factory, wrapper release, registry and launcher bindings passed")
