#!/usr/bin/env python3
"""Host checks for production runtime/components without a firmware runner.

    python3 tests/run_native_checks.py

Firmware calls are mocked; module parsing, registry, components and page owner
logic execute unchanged. ARM compilation/ELF and device checks remain separate.
"""
import argparse
import subprocess
import sys
import tempfile
import os
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# Keep this selection explicit. Discovery also includes installer templates
# and script runtimes which are independent of the native ABI checks.
NATIVE_SUITES = (
    "build_cli", "cube_modules", "cube_package", "detached_cube", "elf_postprocess", "file_image",
    "module_package", "settings_abi", "theme_approvals", "thumb_relocation",
)


def run(args, env=None):
    command=[str(arg) for arg in args]
    if os.name=='nt' and Path(command[0]).stem=='clang':
        command.insert(1,'-D_CRT_SECURE_NO_WARNINGS')
    subprocess.run(command, cwd=ROOT, check=True,env=env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native-only", action="store_true",
                        help="Run Rust, C and native build tests without installer or script suites")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="chaos-native-checks-") as directory:
        out = Path(directory)
        run(["rustc","--edition=2021","core/build.rs","-o",out/"build-info"])
        version=tomllib.loads((ROOT/"core/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
        environment={**os.environ,"OUT_DIR":str(out),"CARGO_PKG_VERSION":version,"SOURCE_DATE_EPOCH":"1735689600","CHAOS_ASSET_DIR":"/data/chaos/assets/host-tests"}
        run([out/"build-info"],env=environment)
        libraries = {}
        sources = {
            "chaos_ui": "modules/Chaos-UI-Components/src/lib.rs",
            "chaos_module_resource_monitor": "modules/Chaos-Module-ResourceMonitor/src/lib.rs",
        }
        for name, source in sources.items():
            library = out / f"lib{name}.rlib"
            run(["rustc", "--edition=2021", "--crate-name", name, "--crate-type", "rlib", source, "-o", library])
            libraries[name] = library
        sdk = out / "libchaos_sdk.rlib"
        run(["rustc", "--edition=2021", "--crate-name", "chaos_sdk", "--crate-type", "rlib", "sdk/src/lib.rs", "-o", sdk])
        libraries["chaos_sdk"] = sdk
        file_management = out / "libfile_management.rlib"
        module_source = "modules/Chaos-Module-FileManagement/src/lib.rs"
        run(["rustc", "--edition=2021", "--crate-name", "file_management",
             "--crate-type", "rlib", module_source, "--extern", f"chaos_sdk={sdk}",
             "--extern", f"chaos_ui={libraries['chaos_ui']}", "-o", file_management])
        libraries["file_management"] = file_management
        resource_cube=out/"resource_cube"
        run(["rustc","--edition=2021","--test","--cfg",'feature="cube"',
             sources["chaos_module_resource_monitor"],"--extern",f"chaos_sdk={sdk}","-o",resource_cube])
        run([resource_cube])
        c_browser=out/"cube_browser"
        run(["clang","-Wall","-Wextra","-Werror","-I","sdk/include",
             "modules/Chaos-Module-FileManagement/cube/main.c",
             "modules/Chaos-Module-FileManagement/tests/cube_browser.c","-o",c_browser])
        run([c_browser])
        brightness=out/"cube_brightness"
        run(["clang","-Wall","-Wextra","-Werror","-I","sdk/include",
             "modules/Chaos-Module-Brightness/src/main.c",
             "modules/Chaos-Module-Brightness/tests/module.c","-o",brightness])
        run([brightness])
        timeout=out/"cube_screen_timeout"
        run(["clang","-Wall","-Wextra","-Werror","-I","sdk/include",
             "modules/Chaos-Module-ScreenTimeout/src/main.c",
             "modules/Chaos-Module-ScreenTimeout/tests/module.c","-o",timeout])
        run([timeout])
        keyboard=out/"cube_keyboard"
        run(["clang","-Wall","-Wextra","-Werror","-I","sdk/include",
             "modules/Chaos-Module-Keyboard/src/main.c","modules/Chaos-Module-Keyboard/tests/module.c","-o",keyboard])
        run([keyboard])
        dictionary=out/"cube_pinyin"
        run(["clang","-Wall","-Wextra","-Werror","modules/Chaos-Module-Keyboard/tests/pinyin.c","-o",dictionary])
        run([dictionary])
        apps = ROOT / "modules/Chaos-Module-ApplicationManagement"
        app_model = out / ("selection.lib" if os.name == "nt" else "selection.a")
        # Match the Cube's no_std entry on Windows to avoid linking Rust std into the C test.
        model = "src/bridge.rs" if os.name == "nt" else "src/model.rs"
        run(["rustc", "--edition=2021", "--crate-type=staticlib", "-C", "panic=abort",
             "-C", "opt-level=2", apps / model, "-o", app_model])
        run(["clang", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", "sdk/include",
             apps / "tests/pages.c", app_model, "-o", out / "application_pages"])
        run([out / "application_pages"])
        for module in ("ScreenFlip", "SystemAbout", "NSHTerminal", "PowerSaver",
                       "GyroPointer", "BluetoothName", "FloatingDot", "ScreenCapture", "QuickAppAnimation", "SystemAppearance"):
            binary=out/("cube_"+module)
            directory=ROOT/("modules/Chaos-Module-"+module)
            recipe=tomllib.loads((directory/"cube/build.toml").read_text(encoding="utf-8"))
            extra=[]
            if "rust_model" in recipe:
                source=directory/recipe["rust_model"]
                lib=out/(module+(".lib" if os.name=="nt" else ".a"))
                run(["rustc","--edition=2021","--crate-type=staticlib","-C","panic=abort",
                     "-C","opt-level=2",source,"-o",lib])
                # Discard unused libcore unwinding sections in panic=abort models.
                extra = [lib]
                if sys.platform == "darwin":
                    extra.append("-Wl,-dead_strip")
                elif sys.platform.startswith("linux"):
                    extra.append("-Wl,--gc-sections")
            run(["clang","-Wall","-Wextra","-Werror","-I","sdk/include",
                 "modules/Chaos-Module-"+module+"/tests.c",*extra,"-o",binary])
            run([binary])
        run(["rustc", "--edition=2021", "--test", "tests/scene_cache.rs", "-o", out/"scene_cache"])
        run([out/"scene_cache"])
        for suite in ("grid", "blur"):
            target = out / ("appearance_" + suite)
            for shape in ("336x480", "432x514"):
                run(["rustc", "--edition=2021", "--test", "--cfg", f'feature="display-{shape}"',
                     f"modules/Chaos-Module-SystemAppearance/tests/{suite}.rs", "-o", target])
                run([target])
        for module in ("DateSettings", "TimeSettings"):
            binary=out/("cube_"+module)
            run(["clang","-Wall","-Wextra","-Werror","-I","sdk/include","-I",str(ROOT),
                 '-DMODULE_SOURCE="modules/Chaos-Module-'+module+'/src/main.c"',
                 "tests/calendar_cube.c","-o",binary])
            run([binary])
        tests = [
            ("motion_runtime", "tests/motion_runtime.rs", ["chaos_ui"]),
            ("dot_overlay", "tests/dot_overlay.rs", ["chaos_ui"]),
            ("capture_worker", "tests/capture_worker.rs", ["chaos_ui"]),
            ("page_settling", "core/src/page_transition/settling.rs", ["chaos_ui"]),
            ("page_transition", "tests/page_transition.rs", ["chaos_ui"]),
            ("navigation_gesture", "tests/navigation_gesture.rs", ["chaos_ui"]),
            ("status_rows", "tests/status_rows.rs", ["chaos_ui"]),
            ("transition_runtime", "tests/transition_runtime.rs", []),
            ("theme_indexed","tests/theme_indexed.rs",[]),
            ("watch_indexed", "core/src/platform/p67_display/home/watch_indexed.rs", []),
            ("watch_geometry", "tests/watch_geometry.rs", []),
            ("dial_pixels", "core/src/platform/p67_display/dial_pixels.rs", []),
            ("scene_pixels","tests/scene_pixels.rs",[]),
            ("card_order","tests/card_order.rs",[]),
            ("health_views","tests/health_views.rs",[]),
            ("p65_health","tests/p65_health.rs",[]),
            ("n67_health","tests/p65_health.rs",[]),
            ("health_views_v3","tests/health_views_v3.rs",[]),
            ("health_storage","tests/health_storage.rs",[]),
            ("scene_memory","tests/scene_memory.rs",[]),
            ("calendar","tests/calendar.rs",[]),
            ("transfer_display","tests/transfer_display.rs",[]),
            ("terminal","tests/terminal.rs",[]),
            ("bluetooth_name","tests/bluetooth_name.rs",[]),
            ("device_identity","tests/device_identity.rs",[]),
            ("cube_dispatch", "core/src/cube_dispatch.rs", []),
            ("cube_consent", "tests/cube_consent.rs", []),
            ("p67_discovery", "core/src/platform/p67_discovery.rs", []),
            ("cube_input","tests/cube_input.rs",["chaos_ui"]),
            ("plugin_files","core/src/plugin_files.rs",["chaos_sdk"]),
            ("app_registration", "tests/app_registration.rs", []),
            ("p67_applications", "tests/p67_applications.rs", []),
            ("application_selection", apps / "src/model.rs", []),
            ("lvgl_events", "core/src/platform/events.rs", []),
            ("ui_images", "tests/ui_images.rs", ["chaos_ui"]),
            ("io_access", "tests/io_access.rs", []),
            ("connect_wire", "tests/connect_wire.rs", []),
            ("connect_session", "tests/connect_session.rs", []),
            ("connect_delivery", "tests/connect_delivery.rs", []),
            ("connect_media", "tests/connect_media.rs", ["chaos_sdk"]),
            ("metrics", "tests/metrics.rs", []),
            ("settings_entry", "tests/settings_entry.rs", []),
            ("components", sources["chaos_ui"], []),
            ("resource_monitor", sources["chaos_module_resource_monitor"], []),
            ("home_cards","tests/home_cards.rs",["chaos_sdk","chaos_ui"]),
            ("homepage_runtime", "tests/homepage_runtime.rs", list(sources)),
            ("module_lifecycle", "tests/module_lifecycle.rs",
             ["chaos_sdk", "file_management"]),
            ("file_management_page", "tests/file_management_page.rs",
             ["chaos_sdk", "chaos_ui", "file_management"]),
        ]
        for name, source, dependencies in tests:
            print(f"[native] {name}", flush=True)
            command = ["rustc", "--edition=2021", "--test", source, "-L", f"dependency={out}", "-o", out / name]
            if name == "motion_runtime":
                command += ["--cfg", 'feature="cube-intake"']
            if name == "n67_health":
                command += ["--cfg", "chaos_n67"]
            if name == "p65_health":
                command += ["--cfg", "chaos_p65"]
            if name == "health_views_v3":
                command += ["--cfg", "chaos_p67_v4"]
            for dependency in dependencies:
                command += ["--extern", f"{dependency}={libraries[dependency]}"]
            run(command,env=environment)
            run([out / name])
            if name in ("scene_pixels", "lvgl_events"):
                run([*command, "--cfg", "chaos_p65"], env=environment)
                run([out / name])
            if name == "page_transition":
                run([*command, "--cfg", "chaos_application_service"], env=environment)
                run([out / name])
            if name in ("lvgl_events", "app_registration"):
                run([*command, "--cfg", "chaos_p67_v4"], env=environment)
                run([out / name])
        transactions = ["cargo", "test", "--locked", "--offline", "-p", "chaos_core",
                        "--features", "cube-intake", "--test", "p67_app_transactions",
                        "--target-dir", out / "storage-tests"]
        run(transactions)
        flags = os.environ.get("RUSTFLAGS", "")
        run(transactions, env={**os.environ, "RUSTFLAGS": f"{flags} --cfg chaos_p65".strip()})
        if options.native_only:
            run([sys.executable, "-m", "unittest", *(f"tests/test_{s}.py" for s in NATIVE_SUITES)])
        else:
            run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-p", "test_*.py"])


if __name__ == "__main__":
    main()
