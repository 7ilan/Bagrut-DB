"""Writes data/release.json, which tells the program of the latest release when GitHub's API has had too many questions.

    python tools/release_file.py 1.4.2 [dist/Bagrut-DB-Setup.exe]
"""
import hashlib
import json
import sys
from pathlib import Path

version = sys.argv[1]
setup = Path(sys.argv[2] if len(sys.argv) > 2 else "dist/Bagrut-DB-Setup.exe").read_bytes()
name = "Bagrut-DB-Setup.exe"
release = {"tag_name": f"v{version}", "assets": [{
    "name": name, "size": len(setup), "digest": f"sha256:{hashlib.sha256(setup).hexdigest()}",
    "browser_download_url": f"https://github.com/7ilan/Bagrut-DB/releases/download/v{version}/{name}"}]}
Path("data/release.json").write_text(json.dumps(release, indent=2) + "\n", encoding="utf-8", newline="\n")
