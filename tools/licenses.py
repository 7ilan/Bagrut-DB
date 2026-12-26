"""Writes THIRD-PARTY-LICENSES.txt: the licence texts of every library inside the program.

    python -I tools/licenses.py

Run it after a change in Cargo.lock. The installer puts the file beside the program.
"""

import collections
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")


def cargo(*args):
    return subprocess.run(["cargo", *args], cwd=ROOT, capture_output=True, check=True).stdout.decode("utf-8")


def texts(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(NAMES)]
    files += [f for d in folder.iterdir() if d.is_dir() and d.name.upper() in ("LICENSES", "LICENSE") for f in d.iterdir() if f.is_file()]
    if package.get("license_file"):
        files.append(folder / package["license_file"])
    # Slint offers three licences; the program uses the royalty-free one.
    files = [f for f in files if not (package["name"].find("slint") >= 0 and f.name.startswith(("GPL", "LicenseRef-Slint-Software")))]
    return sorted({f.read_text("utf-8", "replace").replace("\r\n", "\n").strip() for f in files})


def main():
    meta = json.loads(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET))
    used = {tuple(line.split()[:2]) for line in
            cargo("tree", "-p", "bagr-app", "-e", "normal", "--target", TARGET, "--prefix", "none", "--locked").splitlines() if line}
    packages = [p for p in meta["packages"] if (p["name"], "v" + p["version"]) in used and p["source"]]
    by_text, without = collections.defaultdict(list), []
    for p in packages:
        found = texts(p)
        for t in found:
            by_text[t].append(f"{p['name']} {p['version']}")
        if not found:
            without.append(p)
    line = "=" * 100
    out = ["Bagrut DB is made with these open source libraries. Thank you to their authors.", ""]
    out += [f"{p['name']} {p['version']}  ({p['license']})  {p['repository'] or ''}".rstrip() for p in packages]
    out += ["", "Slint is used under the Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0.",
            "Libraries that offer Apache-2.0 or MIT are used under MIT where it is offered.", ""]
    fonts = (ROOT / "design/fonts/OFL.txt").read_text("utf-8").replace("\r\n", "\n").strip()
    for text, names in [(fonts, ["Fonts: Rubik, David Libre"])] + sorted(by_text.items(), key=lambda kv: kv[1]):
        out += [line, ", ".join(names), line, "", text, ""]
    out += [line, "Libraries whose package has no licence file. The standard text of their licence is above.", line, ""]
    out += [f"{p['name']} {p['version']}  ({p['license']})  Copyright (c) {', '.join(p['authors']) or 'its authors'}" for p in without]
    out.append("")
    (ROOT / "THIRD-PARTY-LICENSES.txt").write_text("\n".join(out), "utf-8", newline="\n")
    print(len(packages), "libraries,", len(by_text), "texts; no text in the package:")
    for p in without:
        print("  ", p["name"], p["version"], p["license"], p["authors"])


if __name__ == "__main__":
    sys.exit(main())
