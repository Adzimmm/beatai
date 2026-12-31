#!/usr/bin/env python3
"""Put this version of BeatAI in AI Suite's list. Without --publish it only shows what would change.

The Windows zip that pack/make_windows.sh made is packed again as AI Suite takes it (dist/suite) and goes into a release
of this repository; then BeatAI's entry goes into
suite.json of Adzimmm/AI-Suite. The other apps' entries stay as they are. The same steps as PremiereAI's publish-apps.ps1.
"""
import hashlib, json, re, shutil, subprocess, sys, time, urllib.error, urllib.request, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MINE, SUITE, TAG = "Adzimmm/beatai", "Adzimmm/AI-Suite", "suite"
OUT = ROOT / "dist/suite"
TEXT = {
    "title": "BeatAI",
    "tagline": "Music studio",
    "description": "Make beats and whole songs with patterns, a piano roll and a mixer. It has gamelan, kompang and synth sounds "
    "built in, and its Agent writes the notes and arranges the song with you.",
    "order": 90,
    "min_suite": "0.24.1",
    "needs": ["tools"],
}


def gh(*args):
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def assets(repo, tag):
    r = json.loads(gh("api", f"repos/{repo}/releases/tags/{tag}"))
    return r, {a["name"]: a for a in r["assets"]}


def live():
    _, a = assets(SUITE, TAG)
    text = gh("api", "-H", "Accept: application/octet-stream", f"repos/{SUITE}/releases/assets/{a['suite.json']['id']}")
    return text, json.loads(text), a


def pack():
    """the app's files at the top, and no tools: AI Suite has its own, one for all apps"""
    version = re.search(r'^version *= *"(.*)"', (ROOT / "Cargo.toml").read_text(), re.M)[1]
    shutil.rmtree(OUT, ignore_errors=True)
    OUT.mkdir(parents=True)
    with zipfile.ZipFile(ROOT / f"dist/BeatAI-{version}-windows-x64.zip") as z:
        files = {i.filename.removeprefix("BeatAI/"): (i, z.read(i)) for i in z.infolist() if not i.is_dir()}
    files = {n: f for n, f in files.items() if not n.startswith("tools/")}
    commit = json.loads(files["adzim/build.json"][1])["commit"]
    with zipfile.ZipFile(OUT / f"BeatAI-{commit[:8]}.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for n, (i, data) in files.items():
            z.writestr(zipfile.ZipInfo(n, i.date_time), data, zipfile.ZIP_DEFLATED)
    pic = files["adzim/icon.png"][1]
    (OUT / f"BeatAI-icon-{hashlib.sha256(pic).hexdigest()[:8]}.png").write_bytes(pic)


def entry():
    zips, pics = list(OUT.glob("BeatAI-*.zip")), list(OUT.glob("BeatAI-icon-*.png"))
    assert len(zips) == 1 and len(pics) == 1, "run pack/make_windows.sh first"
    file, pic = zips[0], pics[0]
    with zipfile.ZipFile(file) as z:
        assert z.testzip() is None
        names = z.namelist()
        assert "BeatAI.exe" in names and "adzim/build.json" in names and "adzim/agent_boot.py" in names
        assert not [n for n in names if n.startswith(("tools/", "/")) or ".." in n or "__pycache__" in n]
        for n in names:
            assert not re.search(rb"/Users/[a-z]+/|C:\\Users\\", z.read(n)), f"{n} holds a folder of a computer"
        b = json.loads(z.read("adzim/build.json"))
        unpacked = sum(i.file_size for i in z.infolist())
    assert file.name == f"BeatAI-{b['commit'][:8]}.zip" and pic.name == f"BeatAI-icon-{sha(pic)[:8]}.png"
    e = {"name": "BeatAI", "kind": "app", "version": b["version"], "commit": b["commit"], "built": b["built"]}
    e |= {"file": file.name, "size": file.stat().st_size, "unpacked": unpacked, "sha256": sha(file)}
    e |= {"repo": MINE.split("/")[1], "tag": f"v{b['version']}-{b['commit'][:8]}"} | TEXT
    e |= {"icon": pic.name, "icon_sha256": sha(pic)}
    assert len(e["tagline"]) <= 60 and len(e["description"]) <= 240 and pic.stat().st_size <= 512 * 1024
    return e, file, pic


def main():
    publish = "--publish" in sys.argv
    pack()
    e, file, pic = entry()
    text, old, _ = live()
    was = [p for p in old["packages"] if p["name"] == "BeatAI"]
    assert not was or was[0]["built"] < e["built"], "the public one is not older"
    new = dict(old, revision=old["revision"] + 1, updated=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
    new["packages"] = [e if p["name"] == "BeatAI" else p for p in old["packages"]] + ([] if was else [e])
    rest = lambda d: [p for p in d["packages"] if p["name"] != "BeatAI"]
    assert rest(new) == rest(old)
    print(json.dumps(e, indent=2))
    print(f"The list: {old['revision']} -> {new['revision']}, {len(new['packages'])} packages")
    if not publish:
        return print("Nothing was published. To publish: the same with --publish")

    # the files first and the list last, so it never names a file that is not there
    urllib.request.urlopen(f"https://api.github.com/repos/{MINE}/commits/{e['commit']}").close()  # everybody can see it
    note = OUT / "note.md"
    note.write_text(
        f"BeatAI {e['version']} for Windows. It was built on a Mac and has not run on a real Windows PC yet.\n\nTo install it, get [AI Suite](https://github.com/{SUITE}/releases/latest) "
        f"and click **Install** on BeatAI. For the setup and the Mac's disk image see "
        f"[v{e['version']}](https://github.com/{MINE}/releases/tag/v{e['version']}).\n")
    try:
        _, there = assets(MINE, e["tag"])
    except subprocess.CalledProcessError:
        gh("release", "create", e["tag"], "-R", MINE, "--target", e["commit"], "--prerelease", "--title",
           f"BeatAI {e['version']} (AI Suite)", "--notes-file", str(note))
        there = {}
    for f in (file, pic):
        if f.name not in there:
            gh("release", "upload", e["tag"], str(f), "-R", MINE)
    for f in (file, pic):  # as AI Suite asks for it, with no account
        for last in [False] * 20 + [True]:  # a new release takes some minutes to be there for all
            try:
                with urllib.request.urlopen(f"https://github.com/{MINE}/releases/download/{e['tag']}/{f.name}") as r:
                    got = r.read()
                break
            except urllib.error.HTTPError:
                if last:
                    raise
                time.sleep(20)
        assert hashlib.sha256(got).hexdigest() == sha(f), f"{f.name} did not arrive whole"
    new_file = OUT / "suite.json"
    new_file.write_text(json.dumps(new, indent=2, ensure_ascii=False) + "\n")
    (OUT / f"suite-{old['revision']}.json").write_text(text)
    nxt = OUT / f"suite-next-{sha(new_file)[:8]}.json"
    nxt.write_bytes(new_file.read_bytes())
    gh("release", "upload", TAG, str(nxt), "-R", SUITE)
    now, _, a = live()
    assert now == text, "someone published in the meantime: run it again"
    assert a[nxt.name]["digest"] == "sha256:" + sha(new_file)
    kept = f"suite-{old['revision']}.json"
    assert kept not in a
    rename = lambda asset, to: gh("api", "-X", "PATCH", f"repos/{SUITE}/releases/assets/{asset['id']}", "-f", f"name={to}")
    rename(a["suite.json"], kept)
    try:
        rename(a[nxt.name], "suite.json")
    except subprocess.CalledProcessError:
        rename(a["suite.json"], "suite.json")
        raise
    print("Published. The old list is", kept, "in the same release.")


main()
