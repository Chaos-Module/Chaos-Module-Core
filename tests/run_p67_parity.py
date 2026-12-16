"""Rebuild and verify offline P67 evidence from the old AP and the new full OTA.

This suite never authorizes native builds or sends data to a device. Per-test
logs, the business ABI report and the summary are local build outputs.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib

from p67_v4_firmware import FW, ROOT, inputs
from run_p67_stock_module_checks import TARGET as BASELINE, identify_p67
from toolchain.cube_modules import git
from toolchain.installer_preview import verify_firmware

OUT = ROOT / "build" / FW.name / "host-checks"
PY = sys.executable


def cases(old, ap, ota, lua, native_only=False):
    if native_only:
        yield "native", [PY, "tests/run_native_checks.py", "--native-only"]
    else:
        yield "native", [PY, "tests/run_native_checks.py"]
        yield "build-preview", [PY, "build.py", "--target", FW.name, "--ui-baseline", ota]
        yield "check-preview", [PY, "tests/verify_p67_identity.py", ota, "--lua", lua]
        yield "watchface-identity", [lua, "tests/watchface_identity.lua"]
        yield "theme-delivery", [PY, "tests/run_theme_delivery_checks.py", "--p67-aps", old, ap]
    yield "lvgl-events", [PY, "tests/run_p67_event_numbers.py", old, ap]
    for target, image in ((BASELINE, old), (FW.name, ap)):
        yield f"{target}-core", [PY, "tests/check_p67_core.py", image]
        for suite in ("native_app_registry_checks", "brightness_firmware_checks", "calendar_firmware_checks",
                      "rotation_firmware_checks", "screen_timeout_firmware_checks", "terminal_firmware_checks"):
            yield f"{target}-{suite}", [PY, f"tests/run_{suite}.py", target, image]
        yield f"{target}-scroll", [PY, "tests/run_keyboard_scroll_abi_checks.py", image, target]
        for suite in ("bluetooth_name_firmware_checks", "navigation_firmware_checks", "theme_firmware_checks",
                      "p67_spp_probe", "p67_connect_worker"):
            yield f"{target}-{suite}", [PY, f"tests/run_{suite}.py", image]
    yield "baseline-about", [PY, "tests/run_about_layout_firmware_checks.py", BASELINE, old]
    yield "baseline-health", [PY, "tests/run_health_firmware_checks.py", old]
    yield "baseline-surfaces", [PY, "tests/run_surface_firmware_checks.py", old]
    # Only tracked, single-AP regressions participate in discovery.
    scripts = git(ROOT, "ls-files", "--", "tests/run_p67_v4_*.py").splitlines()
    assert "tests/run_p67_v4_modules.py" in scripts
    for script in scripts:
        yield Path(script).stem.removeprefix("run_p67_"), [PY, script, ap]


def summarize(revision, digest, native_only=False):
    business = json.loads((OUT / "business-abi.json").read_text())
    assert business["source_commit"] == revision and business["ap_sha256"] == digest
    assert business["target"] == FW.name and business["baseline"] == BASELINE and not business["deployed"]
    modules = business["modules"]
    assert modules and len({m["id"] for m in modules}) == len(modules)
    for module in modules:
        life = module["lifecycle"]
        assert life["cycles"] == 2 and life["rendered"] == list(range(module["pages"]))
    coverage = dict(modules=len(modules), pages=sum(m["pages"] for m in modules),
                    readouts=sum(m["lifecycle"]["readouts"] for m in modules),
                    navigation_events=sum(m["lifecycle"]["navigation_events"] for m in modules))
    if not native_only:
        preview = ROOT / "dist" / FW.name / "chaos-ui.bin"
        coverage["preview_sha256"] = sha256(preview.read_bytes()).hexdigest()
    return coverage


def run(args):
    profile = tomllib.loads((FW / "profile.toml").read_text())
    ap = verify_firmware(args.ota, profile)
    _, _, symbols = inputs(ap)
    baseline = args.baseline_ap.read_bytes()
    if identify_p67(baseline) != BASELINE:
        raise ValueError(f"Baseline must be the exact {BASELINE} AP")
    revision = git(ROOT, "rev-parse", "HEAD")
    status = git(ROOT, "status", "--porcelain")
    results = []
    report = dict(target=FW.name, baseline=BASELINE, native_only=args.native_only,
                  ap_sha256=profile["ap_sha256"],
                  ota_sha256=profile["ota_sha256"], baseline_ap_sha256=sha256(baseline).hexdigest(),
                  bindings=len(symbols), source_commit=revision, source_dirty=bool(status),
                  native_ready=profile["native_ready"], device_verified=False, checks=results, passed=False)
    logs = OUT / "native" if args.native_only else OUT
    logs.mkdir(parents=True, exist_ok=True)
    summary = OUT / ("native-parity.json" if args.native_only else "parity.json")

    def publish():
        temp = summary.with_suffix(".tmp")
        temp.write_text(json.dumps(report, indent=2) + "\n")
        temp.replace(summary)

    publish()
    with tempfile.TemporaryDirectory(prefix="p67-offline-") as tmp:
        image = Path(tmp) / "vela_ap.bin"
        image.write_bytes(ap)
        jobs = list(cases(args.baseline_ap, image, args.ota, args.lua, args.native_only))
        assert len({name for name, _ in jobs}) == len(jobs)
        for i, (name, command) in enumerate(jobs, 1):
            print(f"[{i}/{len(jobs)}] {name}", flush=True)
            log = logs / (name + ".log")
            with log.open("wb") as stream:
                rc = subprocess.run(command, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT).returncode
            results.append(dict(name=name, exit_code=rc, log=log.relative_to(OUT).as_posix()))
            if rc:
                print(log.read_text(errors="replace")[-1500:], file=sys.stderr)
            publish()
    failures = [r["name"] for r in results if r["exit_code"]]
    if failures:
        raise SystemExit(f"Failed checks: {', '.join(failures)}. See {summary}")
    if revision != git(ROOT, "rev-parse", "HEAD") or status != git(ROOT, "status", "--porcelain"):
        raise SystemExit("Source revision or worktree status changed during verification")
    report.update(summarize(revision, profile["ap_sha256"], args.native_only), passed=True)
    publish()
    print(f"{len(results)} offline checks passed. Device verification remains pending. Report at {summary}")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without Python optimization to keep verification assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-ap", required=True, type=Path, help="3.101.043 vela_ap.bin")
    parser.add_argument("--ota", required=True, type=Path, help="4.103.053 full OTA")
    parser.add_argument("--native-only", action="store_true",
                        help="Verify Core, firmware and business modules without installer or script checks")
    parser.add_argument("--lua", default="lua")
    args = parser.parse_args()
    args.baseline_ap, args.ota = args.baseline_ap.resolve(), args.ota.resolve()
    run(args)
