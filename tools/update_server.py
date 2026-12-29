"""Stands for GitHub and the Ministry's site, to test the updates of a harness build (crates/bagr-app/README.md).

    python -I tools/update_server.py PORT [--exam 35572-2027-1=FILE.pdf ...] [--solution 35572-2027-1=FILE.pdf ...]
        [--listed ID ...] [--release 9.9.9=SETUP.exe] [--mode ok|bot|cut|error] [--bad-hash] [--full]

An exam that is served is also in the list of the archive page, unless --unlisted. Prints one line per request.
"""
import argparse
import hashlib
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
ap.add_argument("port", type=int)
ap.add_argument("--exam", action="append", default=[])
ap.add_argument("--solution", action="append", default=[])
ap.add_argument("--listed", action="append", default=["35572-2026-8"])
ap.add_argument("--unlisted", action="store_true")
ap.add_argument("--release")
ap.add_argument("--mode", choices=("ok", "bot", "cut", "error"), default="ok")
ap.add_argument("--bad-hash", action="store_true")
ap.add_argument("--full", action="store_true", help="the API answers 403, and only /release.json tells of the release")
args = ap.parse_args()

BASE = f"http://127.0.0.1:{args.port}"
exams = dict(e.split("=", 1) for e in args.exam)
solutions = dict(e.split("=", 1) for e in args.solution)
files = {}
for exam_id, path in exams.items():
    code, year, month = exam_id.split("-")
    files[f"/sheeloney_bagrut/{year}/{month}/HEB/{code}.PDF"] = Path(path).read_bytes()
for exam_id, path in solutions.items():
    code, year, month = exam_id.split("-")
    files[f"/sheeloney_bagrut/Pitronot_bagrut/{year}/{month}/pitron-0{code}-00-HEB.pdf"] = Path(path).read_bytes()
setup = Path(args.release.split("=", 1)[1]).read_bytes() if args.release else b""


def rows():
    listed = ([] if args.unlisted else sorted(exams, key=lambda i: i.split("-")[1:], reverse=True)) + args.listed
    for exam_id in listed:
        code, year, month = exam_id.split("-")
        yield {"semel_sheelon": code, "shana": year, "code_moed": f"{int(month):02}", "code_safa": 1, "kod_mikzoa": 35,
               "question": "http://example.invalid/x.pdf", "pitron": "x" if exam_id in solutions else None}


class Handler(BaseHTTPRequestHandler):
    def answer(self, status, kind="text/html", body=b"", cut=False, **headers):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers.items():
            self.send_header(name, value)
        self.end_headers()
        if self.command != "HEAD" and status == 200:
            self.wfile.write(body[: len(body) // 2] if cut else body)
        self.close_connection = True
        print(self.command, self.path, status, self.headers.get("User-Agent"), flush=True)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/latest" and args.full:
            return self.answer(403)
        if path in ("/latest", "/release.json"):
            if not args.release:
                return self.answer(404)
            version = args.release.split("=", 1)[0]
            digest = hashlib.sha256(setup + b"x" * args.bad_hash).hexdigest()
            body = json.dumps({"tag_name": f"v{version}", "draft": False, "prerelease": False, "assets": [{
                "name": "Bagrut-DB-Setup.exe", "size": len(setup), "digest": f"sha256:{digest}",
                "browser_download_url": f"{BASE}/download/v{version}/Bagrut-DB-Setup.exe"}]}).encode()
            tag = f'W/"{hashlib.sha256(body).hexdigest()}"'
            if self.headers.get("If-None-Match") == tag:
                return self.answer(304)
            return self.answer(200, "application/json; charset=utf-8", body, ETag=tag)
        if path.startswith("/download/"):
            return self.answer(302, Location=f"{BASE}/file")
        if path == "/file":
            return self.answer(200, "application/octet-stream", setup, cut=args.mode == "cut")
        if args.mode == "bot":
            return self.answer(200, "text/html; charset=utf-8", b"<html>Please prove that you are not a robot</html>")
        if args.mode == "error":
            return self.answer(503)
        if path == "/bagmgr/Ajax.ashx":
            body = json.dumps(list(rows()), indent=2).encode()
            return self.answer(200, "text/html; charset=utf-8", body)
        if path in files:
            return self.answer(200, "application/pdf", files[path], cut=args.mode == "cut")
        self.answer(404)

    do_HEAD = do_GET

    def log_message(self, *_):
        pass


ThreadingHTTPServer(("127.0.0.1", args.port), Handler).serve_forever()
