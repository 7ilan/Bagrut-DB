"""Fetch the exam PDFs and build data/manifest.json (format: docs/PLAN.md).

    python -I tools/fetch.py              fetch what is new, verify the rest, rebuild the manifest
    python -I tools/fetch.py --reprobe    also ask again about sittings recorded as missing
    python -I tools/fetch.py --offline    no network: rebuild from the manifest and the files present

A sitting already in the manifest is not probed again, so a rerun makes few requests or none.
"problem" notes written by hand in the manifest are kept while the file's sha256 is unchanged.
Requests are sequential and slow on purpose. If the server refuses or answers oddly, we stop.
"""
import argparse
import hashlib
import json
import sys
import time
import urllib.error
import urllib.request
from collections import defaultdict
from pathlib import Path

import pypdfium2 as pdfium
import pypdfium2.raw as raw

ROOT = Path(__file__).resolve().parent.parent
PDF_DIR = ROOT / "data" / "pdf"
MANIFEST = ROOT / "data" / "manifest.json"

# Only these codes are approved for download (the user, 2026-12-24: all of 3, 4 and 5 units). Ask before adding any.
# code: units, which paper of the set it is, first and last year to ask about.
PAPERS = {
    "35007": (5, 2, 2003, 2026), "35807": (5, 2, 2003, 2026), "35582": (5, 2, 2003, 2026), "35572": (5, 2, 2003, 2026),
    "35006": (5, 1, 2003, 2014), "35806": (5, 1, 2008, 2020), "35581": (5, 1, 2014, 2026), "35571": (5, 1, 2021, 2026),
    "35004": (4, 1, 2003, 2014), "35804": (4, 1, 2008, 2020), "35481": (4, 1, 2014, 2026), "35471": (4, 1, 2021, 2026),
    "35005": (4, 2, 2003, 2014), "35805": (4, 2, 2008, 2020), "35482": (4, 2, 2014, 2026), "35472": (4, 2, 2021, 2026),
    "35001": (3, 1, 2003, 2014), "35801": (3, 1, 2008, 2020), "35182": (3, 1, 2014, 2026), "35172": (3, 1, 2021, 2026),
    "35002": (3, 2, 2003, 2014), "35802": (3, 2, 2008, 2020), "35381": (3, 2, 2014, 2026), "35371": (3, 2, 2021, 2026),
    "35003": (3, 3, 2003, 2014), "35803": (3, 3, 2008, 2020), "35382": (3, 3, 2014, 2026), "35372": (3, 3, 2021, 2026),
}
CODES = {c: {"units": u, "paper": p} for c, (u, p, _, _) in PAPERS.items()}
MONTHS = (1, 6, 8)
# Other sittings: winter for those who missed it (2), late winter (3), special summer (9). All that the Ministry's list has;
# on 2026-12-29 every other month from 2003 on was asked for as well, and there was nothing.
SPECIAL = ((2021, 2), (2021, 3), (2021, 9), (2022, 2))
# Probed by hand before this tool existed.
KNOWN_MISSING = {"35007-2003-1", "35007-2003-6", "35007-2003-8", "35007-2004-1", "35007-2004-8",
                 "35807-2018-6", "35807-2018-8", "35807-2019-1", "35807-2019-6", "35807-2019-8"}

URL = "https://meyda.education.gov.il/sheeloney_bagrut/{year}/{month}/HEB/{code}.PDF"
HEADERS = {"User-Agent": "Mozilla/5.0 (compatible; pdf-fetcher/1.0)"}
DELAY = 0.5


class Blocked(Exception):
    """The server did something other than serve a PDF or say 404."""


def split_id(exam_id):
    code, year, month = exam_id.split("-")
    return code, int(year), int(month)


def month_of(exam_id):
    return split_id(exam_id)[2]


def url_of(exam_id):
    code, year, month = split_id(exam_id)
    return URL.format(code=code, year=year, month=month)


def request(exam_id, method):
    """Return the PDF bytes (b"" for HEAD), or None when the sitting is not there."""
    url = url_of(exam_id)
    for attempt in range(3):
        time.sleep(DELAY + 3 * attempt)
        try:
            req = urllib.request.Request(url, headers=HEADERS, method=method)
            with urllib.request.urlopen(req, timeout=60) as r:
                ctype = r.headers.get_content_type()
                if r.status != 200 or ctype != "application/pdf":
                    raise Blocked(f"{method} {url}: {r.status} {ctype} (bot check?)")
                body = r.read()
                size = r.headers.get("Content-Length")
                if method == "GET" and size and int(size) != len(body):
                    raise OSError("truncated download")
                return body
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise Blocked(f"{method} {url}: HTTP {e.code}") from e
        except OSError as e:  # timeouts and dropped connections: try again
            error = e
    raise Blocked(f"{method} {url}: {error}")


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def inspect(path):
    """Open the PDF; return (pages, text_layer, encrypted). Raises if it cannot be opened."""
    doc = pdfium.PdfDocument(path)
    try:
        with_text = 0
        for i in range(len(doc)):
            text = doc[i].get_textpage().get_text_range()
            with_text += sum(not c.isspace() for c in text) >= 20
        layer = "none" if not with_text else "full" if with_text == len(doc) else "partial"
        encrypted = raw.FPDF_GetSecurityHandlerRevision(doc) != -1
        return len(doc), layer, encrypted
    finally:
        doc.close()


def download(exam_id, path):
    body = request(exam_id, "GET")
    if body is None:
        raise Blocked(f"{exam_id}: HEAD said 200 but GET said 404")
    if not body.startswith(b"%PDF"):
        raise Blocked(f"{exam_id}: the body is not a PDF")
    tmp = path.with_suffix(".tmp")
    tmp.write_bytes(body)
    inspect(tmp)
    tmp.replace(path)


def entry_for(exam_id, path, old):
    code, year, month = split_id(exam_id)
    data = path.read_bytes()
    digest = sha256(data)
    pages, layer, encrypted = inspect(path)
    entry = {"id": exam_id, "code": code, **CODES[code], "year": year, "month": month,
             "season": "winter" if month < 6 else "summer",
             "moed": {1: "a", 6: "a", 8: "b"}.get(month, "special"),
             "url": url_of(exam_id), "bytes": len(data), "sha256": digest,
             "pages": pages, "text_layer": layer}
    if old and old["sha256"] == digest and "problem" in old:
        entry["problem"] = old["problem"]
    return entry, encrypted


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    ap.add_argument("--reprobe", action="store_true")
    ap.add_argument("--offline", action="store_true")
    args = ap.parse_args()

    PDF_DIR.mkdir(parents=True, exist_ok=True)
    old = json.loads(MANIFEST.read_text("utf-8")) if MANIFEST.exists() else {"exams": [], "missing": []}
    known = {e["id"]: e for e in old["exams"]}
    old_missing = set(old["missing"]) | KNOWN_MISSING
    exams, missing, encrypted, stopped = {}, set(), [], None

    for exam_id in (f"{c}-{y}-{m}" for c, (_, _, a, b) in PAPERS.items() for y in range(a, b + 1)
                    for m in sorted((*MONTHS, *(m for sy, m in SPECIAL if sy == y)))):
        path = PDF_DIR / f"{exam_id}.pdf"
        prev = known.get(exam_id)
        try:
            good = path.exists() and (not prev or sha256(path.read_bytes()) == prev["sha256"])
            if not good and not stopped and not args.offline:
                if not prev:
                    if exam_id in old_missing and not args.reprobe:
                        missing.add(exam_id)
                        continue
                    if request(exam_id, "HEAD") is None:
                        if month_of(exam_id) in MONTHS:     # not every paper was held in the others
                            missing.add(exam_id)
                        continue
                download(exam_id, path)
                good = True
                print("downloaded", exam_id, flush=True)
            if good:
                exams[exam_id], enc = entry_for(exam_id, path, prev)
                if enc:
                    encrypted.append(exam_id)
                if prev and prev["sha256"] != exams[exam_id]["sha256"]:
                    print("CHANGED on the server:", exam_id)
                continue
        except Blocked as e:
            stopped = e
            print("STOPPED:", e, flush=True)
        except pdfium.PdfiumError as e:
            print("UNREADABLE:", exam_id, e, flush=True)
        # Not fetched this time: keep whatever was known.
        if prev:
            exams[exam_id] = prev
        elif exam_id in old_missing:
            missing.add(exam_id)

    out = {"schema": 1, "exams": list(exams.values()), "missing": sorted(missing)}
    tmp = MANIFEST.with_suffix(".tmp")
    tmp.write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n", "utf-8", newline="\n")
    tmp.replace(MANIFEST)

    by_hash = defaultdict(list)
    for e in exams.values():
        by_hash[e["sha256"]].append(e["id"])
    print(f"{len(exams)} exams, {len(missing)} missing")
    print("duplicates:", [v for v in by_hash.values() if len(v) > 1])
    print("encrypted:", encrypted)
    for layer in ("partial", "none"):
        print(f"text layer {layer}:", [e["id"] for e in exams.values() if e["text_layer"] == layer])
    print("problems:", {e["id"]: e["problem"] for e in exams.values() if "problem" in e})
    return 1 if stopped else 0


if __name__ == "__main__":
    sys.exit(main())
