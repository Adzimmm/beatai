#!/usr/bin/env python3
"""The app as AI Suite takes it on a Mac: BeatAI-<commit>-mac-arm64.zip, and a .json with its entry for the list.
suite_zip.py BeatAI.app folder"""
import hashlib, json, os, subprocess, sys, tempfile
from pathlib import Path

app, out = Path(sys.argv[1]), Path(sys.argv[2])
b = json.loads((app / "Contents/Resources/adzim/build.json").read_text())
out.mkdir(parents=True, exist_ok=True)
to = out / f"BeatAI-{b['commit'][:8]}-mac-arm64.zip"
to.unlink(missing_ok=True)
subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(to)], check=True)
with tempfile.TemporaryDirectory() as t:
    subprocess.run(["ditto", "-x", "-k", str(to), t], check=True)
    subprocess.run(["codesign", "--verify", "--strict", f"{t}/BeatAI.app"], check=True)
size = sum(os.lstat(f).st_size for f in app.rglob("*") if f.is_file() and not f.is_symlink())
e = {"name": "BeatAI", "version": b["version"], "commit": b["commit"], "built": b["built"], "file": to.name, "size": to.stat().st_size, "unpacked": size, "sha256": hashlib.sha256(to.read_bytes()).hexdigest(), "arch": "arm64"}
to.with_suffix(".json").write_text(json.dumps(e, indent=2) + "\n")
print(to)
