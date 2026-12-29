"""Fetch the official Ministry solutions for the exams in data/manifest.json (Bagrut DB).

    python -I tools/fetch_solutions.py             fetch what is new, verify the rest, rebuild
    python -I tools/fetch_solutions.py --reprobe   also ask again about the ones recorded as missing

Writes data/solutions/{exam_id}.pdf (not in git) and data/solutions.json. What a person judged by
looking ("kind", "problem", "questions") is kept while the file's sha256 is unchanged; a new file
has no "kind" until someone looks at it. Same manners as tools/fetch.py, whose helpers this uses.
"""
import argparse
import json
import sys
import time
import urllib.error
import urllib.request
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))
from fetch import CODES, DELAY, HEADERS, Blocked, inspect, sha256, split_id  # noqa: E402

OUT_DIR = ROOT / "data" / "solutions"
OUT = ROOT / "data" / "solutions.json"
BASE = "https://meyda.education.gov.il/sheeloney_bagrut/Pitronot_bagrut/{year}/{month}/"
# File names seen in the archive, tried in this order.
NAMES = ("pitron-0{code}-00-HEB.pdf",)
# Files with answers for three versions of the exam, with different numbers. The archived exam is
# version alef in all of them (checked by eye), and each version starts on a new page.
# Pages (0-based, inclusive) of version alef; page 0 is a general notice.
VERSION_A = {
    **dict.fromkeys(("35582-2025-1", "35572-2025-1", "35572-2026-1"), [1, 1]),
    **dict.fromkeys(("35582-2022-6", "35582-2022-8", "35582-2023-1", "35582-2023-6", "35582-2023-8",
                     "35582-2024-1", "35582-2024-6", "35582-2024-8", "35582-2025-6", "35582-2025-8",
                     "35572-2026-6", "35572-2026-8"), [1, 2]),
}
JUDGED = ("kind", "problem", "questions", "parts", "small", "show_pages", "show_bottom")


def get(url):
    """Return the PDF bytes, or None when there is no such file. One GET, so no separate HEAD."""
    error = None
    for attempt in range(3):
        time.sleep(DELAY + 3 * attempt)
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=HEADERS), timeout=60) as r:
                ctype = r.headers.get_content_type()
                if r.status != 200 or ctype != "application/pdf":
                    raise Blocked(f"{url}: {r.status} {ctype} (bot check?)")
                body = r.read()
                size = r.headers.get("Content-Length")
                if size and int(size) != len(body):
                    raise OSError("truncated download")
                if not body.startswith(b"%PDF"):
                    raise Blocked(f"{url}: the body is not a PDF")
                return body
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise Blocked(f"{url}: HTTP {e.code}") from e
        except OSError as e:
            error = e
    raise Blocked(f"{url}: {error}")


def fetch(exam_id, urls, path):
    """Try each URL; save the first hit and return its URL, else None."""
    for url in urls:
        body = get(url)
        if body is not None:
            tmp = path.with_suffix(".tmp")
            tmp.write_bytes(body)
            inspect(tmp)
            tmp.replace(path)
            print("downloaded", exam_id, flush=True)
            return url
    return None


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    ap.add_argument("--reprobe", action="store_true")
    args = ap.parse_args()

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    exams = [e["id"] for e in json.loads((ROOT / "data" / "manifest.json").read_text("utf-8"))["exams"]]
    old = json.loads(OUT.read_text("utf-8")) if OUT.exists() else {"solutions": [], "missing": []}
    known = {s["exam_id"]: s for s in old["solutions"]}
    old_missing = set(old["missing"])
    found, missing, stopped = [], [], None

    for exam_id in exams:
        code, year, month = split_id(exam_id)
        if code not in CODES:  # only the approved codes
            continue
        path = OUT_DIR / f"{exam_id}.pdf"
        prev = known.get(exam_id)
        url = prev and prev["url"]
        if not (prev and path.exists() and sha256(path.read_bytes()) == prev["sha256"]):
            if not prev and exam_id in old_missing and not args.reprobe:
                missing.append(exam_id)
                continue
            urls = [url] if prev else [BASE.format(year=year, month=month) + n.format(code=code) for n in NAMES]
            try:
                url = None if stopped else fetch(exam_id, urls, path)
            except Blocked as e:
                stopped, url = e, None
                print("STOPPED:", e, flush=True)
            if url is None:
                if prev:
                    found.append(prev)  # not refreshed this time: keep what was known
                elif not stopped or exam_id in old_missing:
                    missing.append(exam_id)
                continue
        data = path.read_bytes()
        s = {"exam_id": exam_id, "url": url, "bytes": len(data), "sha256": sha256(data), "pages": inspect(path)[0]}
        s["show_pages"] = VERSION_A.get(exam_id, [0, s["pages"] - 1])
        if prev and prev["sha256"] == s["sha256"]:
            s.update({k: prev[k] for k in JUDGED if k in prev})
        found.append(s)

    tmp = OUT.with_suffix(".tmp")
    tmp.write_text(json.dumps({"schema": 1, "solutions": found, "missing": missing},
                              ensure_ascii=False, indent=1) + "\n", "utf-8", newline="\n")
    tmp.replace(OUT)

    by_hash = defaultdict(list)
    for s in found:
        by_hash[s["sha256"]].append(s["exam_id"])
    print(f"{len(found)} solutions, {len(missing)} missing")
    print("duplicates:", [v for v in by_hash.values() if len(v) > 1])
    print("not judged yet:", [s["exam_id"] for s in found if "kind" not in s])
    print("problems:", {s["exam_id"]: s["problem"] for s in found if "problem" in s})
    return 1 if stopped else 0


if __name__ == "__main__":
    sys.exit(main())
