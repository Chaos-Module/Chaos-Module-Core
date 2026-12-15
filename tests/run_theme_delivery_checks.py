"""P67 packer and Lua integration with real files in a disposable directory."""

import argparse
import hashlib
import sys
import tempfile
from pathlib import Path

from lupa import LuaRuntime
from PIL import Image
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain.theme_icons import decode_cipk, encode_cipk, validate_animation
from toolchain.theme_pack import TARGETS, build, delivery, font, icon_files, theme_profile
from verify_artifacts import failures, parse_container

PROPERTIES = {
    "p67-3.101.043": ("ro.build.version=3.101.043\nro.build.customer_version=CONBINE_LTALM078_T3.101.043_08041658\n"
                     "ro.build.id=CONBINE_LTALM078_T3.101.043\n"),
    "p67-4.103.053": ("ro.build.version=4.103.053\nro.build.customer_version=CONBINE_LTALM078_T\n"
                     "ro.build.id=CONBINE_LTALM078_T4.103.053\n"),
}


def stock_properties(target, path):
    image = path.read_bytes()
    profile = theme_profile(target)
    if len(image) != profile["ap_size_bytes"] or hashlib.sha256(image).hexdigest() != profile["ap_sha256"]:
        raise ValueError(f"Expected the exact {target} AP")
    marker = b"build.prop".ljust(16, b"\0")
    start = image.index(marker + b"ro.build.version=") + len(marker)
    data = image[start:image.index(b"\0", start, start + 4097)]
    assert data.endswith(b"\n") and len(data) <= 4096
    return data.decode("utf-8")


MOCK = r"""
local function path(p)
    assert(p:sub(1,12)=="/data/chaos/" or p=="/data/chaos" or p:sub(1,7)=="/asset/")
    assert(not p:find("..",1,true))
    return sandbox..p
end
local open,remove,rename=io.open,os.remove,os.rename
local checks=0
io.open=function(p,mode)
    if p=="/etc/build.prop" then
        assert(mode=="rb")
        checks=checks+1
        if fault=="denied" or (fault=="changed" and checks>1) then return nil end
        if checks>1 and alternate then properties=alternate end
        local first=true
        return {read=function(_,n)
            if first then first=false return properties:sub(1,n) end
        end, close=function() return true end}
    end
    local file,msg,code=open(path(p),mode)
    if not file or mode~="rb" then return file,msg,code end
    local catalog=p:match("/index%.txt$")
    local staged=p:match("/index%.txt%.install$")
    local payload=p:match("%.chaos%-part$")
    local source=p:match("^/asset/")
    if not ((catalog and fault and fault:match("^catalog_"))
        or (staged and fault=="index_eof") or (payload and fault=="resource_eof")
        or (source and fault=="source_eof")) then return file end
    return {
        read=function(_,n)
            if catalog and fault=="catalog_throw" then error("read failed") end
            if catalog and fault=="catalog_short" then return file:read(64) end
            if catalog and fault=="catalog_error" then return file:read(n),"read error",5 end
            if n==1 and fault:match("_eof$") then return nil,"read error",5 end
            return file:read(n)
        end,
        close=function()
            local ok=file:close()
            if catalog and fault=="catalog_close" then return nil,"close error",5 end
            return ok
        end,
    }
end
os.remove=function(p) return remove(path(p)) end
os.rename=function(a,b)
    if fail_commit and b:sub(-9)=="index.txt" then return nil end
    return replace(path(a),path(b))
end
os.execute=function(cmd)
    if cmd:sub(1,6)=="rmdir " then return rmdir(path(cmd:sub(7))) end
    assert(cmd:sub(1,6)=="mkdir ")
    return mkdir(path(cmd:sub(7)))
end
if fault=="sandbox" then os.execute=nil end
if fault=="readonly" then os.rename=nil end
SCRIPT_PATH="/asset/"
local widget={clear_flag=function()end,add_flag=function()end,
  onClicked=function(self,cb) click=cb end,set=function(self,t) message=t.text end}
if modern then
    widget.onClicked=nil
    widget.onevent=function(self,code,cb) assert(code==7 and not click) click=cb end
end
local function view() return widget end
local timer={resume=function() running=true end,pause=function() running=false end,ready=function()end}
local function make(t)
    if fault=="timer_error" then error("timer unavailable") end
    if fault=="no_timer" then return nil end
    timer.cb=t.cb
    return timer
end
if fault=="missing_timer" then make=nil end
if fault=="no_coroutine" then coroutine=nil end
if fault=="no_pause" then timer.pause=nil end
if fault=="bad_resume" then timer.resume=function() error("disabled") end end
if fault=="refuse_resume" then timer.resume=function() return false end end
if fault=="no_ready" then timer.ready=nil end
if fault=="bad_ready" then timer.ready=function() error("unavailable") end end
package.preload.lvgl=function() return {Object=view,Label=view,Font=view,Timer=make,
 OPA=view,FLAG={},ALIGN={},EVENT=modern and {CLICKED=7} or nil,HOR_RES=function()return 336 end,VER_RES=function()return 480 end} end
function run()
 click()
 if running then click() end
 for i=1,30000 do if not running then return message end timer.cb(timer) end
 error("delivery did not terminate")
end
"""


def run_lua(root, script, properties, broken=False, fault=None, alternate=None):
    lua = LuaRuntime()
    lua.globals().sandbox = root.as_posix()
    lua.globals().properties = properties
    lua.globals().modern = "ro.build.version=4.103.053" in properties
    lua.globals().alternate = alternate
    lua.globals().fault = fault

    def mkdir(p):
        try:
            Path(p).mkdir()
        except FileExistsError:
            return False
        return True

    lua.globals().replace = lambda a, b: bool(Path(a).replace(b))
    lua.globals().mkdir = mkdir
    lua.globals().rmdir = lambda p: Path(p).rmdir()
    lua.globals().fail_commit = broken
    lua.execute(MOCK)
    lua.execute(script)
    return lua.globals().run()


def exercise(kind, label, source):
    ids = [exercise_target(kind, label, source, target) for target in TARGETS]
    ids.append(exercise_universal(kind, label, source))
    assert len(set(ids)) == len(TARGETS) + 1


def exercise_universal(kind, label, source):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "both.bin"
        build(kind, label, source, out, target=TARGETS)
        binary = out.read_bytes()
        records = parse_container(binary)
        assert not failures and len(records) == 2
        script = records[0]["payload"].decode()
        payload = "font.ttf" if kind == "font" else "pack.bin"
        assert [r["name"] for r in records] == ["_lua/_Lua/loader.lua", "_lua/_Lua/" + payload]
        assert ".ko" not in script and "insmod" not in script
        for target, properties in PROPERTIES.items():
            root = Path(tmp) / target
            (root / "data").mkdir(parents=True)
            (root / "asset").mkdir()
            (root / "asset" / payload).write_bytes(records[1]["payload"])
            directory = root / "data/chaos" / kind
            other_target = next(key for key in PROPERTIES if key != target)
            other = PROPERTIES[other_target]
            mixed = other.replace("ro.build.version=" + other_target[4:], "ro.build.version=" + target[4:])
            for bad in (properties.replace(target[4:], "4.103.054"), properties + properties,
                        properties.replace("CONBINE_", "UNKNOWN_"), mixed):
                assert "固件" in run_lua(root, script, bad)
                assert not (root / "data/chaos").exists()
            assert "固件已变化" in run_lua(root, script, properties, alternate=other)
            assert not list(directory.iterdir())
            assert "已安装" in run_lua(root, script, properties)
            assert (directory / "index.txt").read_bytes() == b"01 " + label.encode().ljust(12) + b"\n" + b" " * 112
            if kind == "font":
                assert (directory / "st1.ttf").read_bytes() == records[1]["payload"]
            else:
                for name, data in decode_cipk(records[1]["payload"]):
                    assert (directory / "01" / name).read_bytes() == data
        return binary[40:52]


def exercise_target(kind, label, source, target):
    script, data = delivery(kind, label, source, target=target)
    properties = PROPERTIES[target]

    def run(root, script, broken=False):
        return run_lua(root, script, properties, broken)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        # Verify the two records actually shipped, including when the input
        # watchface also contains its own script and legacy native code.
        output = root / "delivery.bin"
        build(kind, label, source, output, target=target)
        records = parse_container(output.read_bytes())
        assert not failures, failures
        payload = "font.ttf" if kind == "font" else "pack.bin"
        assert [(r["name"], r["payload"]) for r in records] == [
            ("_lua/_Lua/loader.lua", script.encode()),
            ("_lua/_Lua/" + payload, data),
        ]
        script = records[0]["payload"].decode()
        data = records[1]["payload"]
        (root / "data").mkdir()
        (root / "asset").mkdir()
        asset = root / "asset" / ("font.ttf" if kind == "font" else "pack.bin")
        directory = root / "data/chaos" / kind
        index = directory / "index.txt"
        assert f'local TARGET_FIRMWARE = "{target[4:]}"' in script
        assert "insmod" not in script and ".ko" not in script
        asset.write_bytes(data)
        other = next(value for key, value in PROPERTIES.items() if key != target)
        for wrong in (other, properties.replace("CONBINE_", "OTHER_"), properties + properties):
            assert "固件" in run_lua(root, script, wrong)
            assert not (root / "data/chaos").exists()
        for fault in ("denied", "sandbox", "readonly"):
            assert "已安装" not in run_lua(root, script, properties, fault=fault)
            assert not (root / "data/chaos").exists()
        for fault in ("missing_timer", "timer_error", "no_timer", "no_coroutine", "no_pause",
                      "bad_resume", "refuse_resume"):
            msg = run_lua(root, script, properties, fault=fault)
            assert msg == "无法启动安装", (fault, msg)
            assert not (root / "data/chaos").exists()
        assert "固件" in run_lua(root, script, properties, fault="changed")
        assert not list(directory.iterdir())
        asset.write_bytes(data[:-1])
        assert "已安装" not in run(root, script) and not index.exists()
        asset.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
        assert "校验失败" in run(root, script) and not index.exists()
        asset.write_bytes(data)
        assert "清单保存失败" in run(root, script, True) and not index.exists()
        assert not list(directory.iterdir())
        previous = b"02 Kept        \n" + b" " * 112
        index.write_bytes(previous)
        for fault in ("catalog_short", "catalog_error", "catalog_throw", "catalog_close",
                      "catalog_eof", "resource_eof", "source_eof", "index_eof"):
            msg = run_lua(root, script, properties, fault=fault)
            assert "已安装" not in msg, (fault, msg)
            assert index.read_bytes() == previous and list(directory.iterdir()) == [index], fault
        msg = run_lua(root, script, properties, fault="no_ready" if target.endswith(".053") else "bad_ready")
        assert "已安装" in msg, msg
        expected = (
            b"02 Kept        \n01 " + label.encode().ljust(12) + b"\n" + b" " * 96
        )
        assert index.read_bytes() == expected
        assert "同名" in run(root, script) and index.read_bytes() == expected
        if kind == "font":
            assert (directory / "st1.ttf").read_bytes() == data
        else:
            for name, body in decode_cipk(data):
                assert (directory / "01" / name).read_bytes() == body
        full = b"".join(b"0%d Other       \n" % i for i in range(1, 9))
        index.write_bytes(full)
        assert "空闲" in run(root, script) and index.read_bytes() == full
        return output.read_bytes()[40:52]


def rejects(f, *args):
    try:
        f(*args)
    except ValueError:
        return
    raise AssertionError(f.__name__)


def sample_font(path):
    """Write a tiny valid SFNT without depending on the host's fonts."""
    builder = FontBuilder(1024, isTTF=True)
    builder.setupGlyphOrder([".notdef", "triangle"])
    builder.setupCharacterMap({0x25B2: "triangle"})
    pen = TTGlyphPen(None)
    pen.moveTo((50, 0))
    pen.lineTo((400, 700))
    pen.lineTo((750, 0))
    pen.closePath()
    builder.setupGlyf({".notdef": TTGlyphPen(None).glyph(), "triangle": pen.glyph()})
    builder.setupHorizontalMetrics({g: (800, 50) for g in builder.font.getGlyphOrder()})
    builder.setupHorizontalHeader(ascent=800, descent=-224)
    builder.setupNameTable({"familyName": "P67 Test", "styleName": "Regular"})
    builder.setupOS2(sTypoAscender=800, sTypoDescender=-224, usWinAscent=800, usWinDescent=224)
    builder.setupPost()
    builder.setupMaxp()
    builder.font.recalcTimestamp = False
    builder.font["head"].created = builder.font["head"].modified = 3850070400
    builder.save(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("font", type=Path, nargs="?", help="SFNT or legacy Chaos font watchface")
    parser.add_argument("icons", type=Path, nargs="?", help="CIPK or legacy Chaos icon watchface")
    parser.add_argument("--font-name", default="文楷")
    parser.add_argument("--icon-name", default="Legacy")
    parser.add_argument("--p67-aps", type=Path, nargs=2, metavar=("AP043", "AP053"),
                        help="use the two exact stock build.prop records instead of synthetic inputs")
    args = parser.parse_args()
    if args.p67_aps:
        PROPERTIES.update({target: stock_properties(target, path)
                           for target, path in zip(TARGETS, args.p67_aps, strict=True)})
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        example = root / "sample.ttf"
        sample_font(example)
        exercise("font", "三角", example)
        d = root / "src"
        d.mkdir()
        first = Image.new("RGB", (96, 96), "red")
        second = Image.new("RGB", (96, 96), "yellow")
        first.save(
            d / "settings.gif",
            save_all=True,
            append_images=[second],
            duration=[60, 40],
            loop=0,
        )
        second.save(d / "alarm.png")
        entries = icon_files(d)
        assert validate_animation(dict(entries)["settings_anim.bin"])["cycle_ms"] == 100
        exercise("icons", "Demo", d)
        f = root / "test.cipk"
        f.write_bytes(encode_cipk(entries))
        assert icon_files(f) == entries
        rejects(decode_cipk, f.read_bytes()[:-1])
        rejects(encode_cipk, [("../x.bin", b"x")])
        f.write_bytes(encode_cipk([("other.bin", b"o")]))
        rejects(icon_files, f)
        f.write_bytes(encode_cipk([("alarm.bin", dict(entries)["alarm.bin"])]))
        exercise("icons", "Classic", f)
        rejects(font, f)
        rejects(delivery, "font", "超过十二个字节", f)
    if args.font:
        exercise("font", args.font_name, args.font)
    if args.icons:
        exercise("icons", args.icon_name, args.icons)
    print(
        "Both P67 targets passed single and universal selection, permission denial, Lua install, "
        "readback, rollback, collision, full catalog, standalone font and mixed CIPK tests."
    )


if __name__ == "__main__":
    main()
