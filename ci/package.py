"""Inspect the native update package produced on the same GitHub runner."""
import json
import plistlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

target = sys.argv[1]
config = json.loads(Path("nsh.json").read_text(encoding="utf-8"))
version = config["version"]
name = config["name"]
folder = Path(".nsh/out")
dist = Path("dist")
dist.mkdir(exist_ok=True)
prefix = f"Longbridge-Enhance-{version}-{target}"
suffix = ".zip" if target.startswith("windows") else ".tar.gz"
archive, = folder.glob(f"*-{version}-{target}{suffix}")

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    if suffix == ".zip":
        with zipfile.ZipFile(archive) as portable:
            portable.extractall(root)
        binary, = root.rglob(name + ".exe")
        if binary.read_bytes() != (folder / name / binary.name).read_bytes():
            raise ValueError("Unexpected update executable")
        shutil.copyfile(folder / (name + "-setup.exe"), dist / (prefix + "-setup.exe"))
    else:
        subprocess.run(["tar", "-xzf", archive, "-C", root], check=True)
        if target.startswith("macos"):
            bundle, = root.glob("*.app")
            subprocess.run(["codesign", "--verify", "--deep", "--strict", bundle], check=True)
            plist = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
            if plist["CFBundleIdentifier"] != config["id"] or plist["CFBundleShortVersionString"] != version:
                raise ValueError("Unexpected bundle metadata")
            binary = bundle / "Contents/MacOS" / plist["CFBundleExecutable"]
            expected = "arm64" if target.endswith("aarch64") else "x86_64"
            if subprocess.check_output(["lipo", "-archs", binary], text=True).split() != [expected]:
                raise ValueError("Unexpected macOS executable architecture")
        else:
            binary, = (p for p in root.rglob("LongbridgeEnhance") if p.is_file())
            deps = subprocess.check_output(["ldd", binary], text=True)
            if "not found" in deps:
                raise ValueError("Missing Linux runtime library")
            app = subprocess.Popen(["xvfb-run", "-a", "dbus-run-session", "--", binary],
                                   start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                app.wait(timeout=6)
                raise ValueError("Linux application exited during startup")
            except subprocess.TimeoutExpired:
                import os
                import signal
                os.killpg(app.pid, signal.SIGTERM)
                app.wait(timeout=15)

shutil.copyfile(archive, dist / (prefix + suffix))
