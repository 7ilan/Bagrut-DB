"""Mark questions that appear in more than one paper of a sitting (same_as), by content."""
import difflib
import itertools
import json
import sys
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
from pagelib import Page

import pypdfium2 as pdfium

TEXT_SAME, IMAGE_SAME = 0.97, 0.97
TEXT_MAYBE, IMAGE_MAYBE = 0.85, 0.85


def features(exam_id):
    from cut import OUT, PDF
    from render import question_image
    data = json.loads((OUT / f"{exam_id}.json").read_text("utf8"))
    doc = pdfium.PdfDocument(PDF / f"{exam_id}.pdf")
    pages, out = {}, []
    for q in data["questions"]:
        text = []
        for s in q["segments"]:
            p = pages.get(s["page"]) or pages.setdefault(s["page"], Page(doc, s["page"]))
            x0, y0, x1, y1 = s["rect"]
            for l in p.lines:
                cs = [c for c in l.chars if x0 <= (c.x0 + c.x1) / 2 <= x1 and y0 <= (c.y0 + c.y1) / 2 <= y1
                      and not any(m[0] <= (c.x0 + c.x1) / 2 <= m[2] and m[1] <= (c.y0 + c.y1) / 2 <= m[3] for m in s["masks"])]
                text += [c.text for c in sorted(cs, key=lambda c: -c.x0)]
        img = np.array(question_image(doc, q, 2.0).convert("L")) < 190
        ys, xs = np.where(img.any(1))[0], np.where(img.any(0))[0]
        out.append((q["id"], "".join(text), img[ys[0]:ys[-1] + 1, xs[0]:xs[-1] + 1].astype(np.uint8)))
    return exam_id, out


def image_match(a, b):
    """Share of ink with ink of the other picture within about one point, at the best small shift."""
    if abs(a.shape[0] - b.shape[0]) > 60 or abs(a.shape[1] - b.shape[1]) > 60:
        return 0.0
    k = np.ones((3, 3), np.uint8)
    h, w = max(a.shape[0], b.shape[0]) + 16, max(a.shape[1], b.shape[1]) + 16
    best = 0.0
    B = np.zeros((h, w), np.uint8); B[8:8 + b.shape[0], 8:8 + b.shape[1]] = b
    Bd = cv2.dilate(B, k)
    for dy in range(-4, 5, 2):
        for right in (0, 1):
            A = np.zeros((h, w), np.uint8)
            x = 8 + (b.shape[1] - a.shape[1] if right else 0)
            if x < 0 or x + a.shape[1] > w: continue
            y = 8 + dy
            if y + a.shape[0] > h: continue
            A[y:y + a.shape[0], x:x + a.shape[1]] = a
            Ad = cv2.dilate(A, k)
            best = max(best, min((A & Bd).sum() / A.sum(), (B & Ad).sum() / B.sum()))
    return float(best)


def compare(job):
    """Best partner in the lower-code paper for every question of the higher one."""
    low, high = job
    rows = []
    for hid, ht, hi in high:
        def ratio(lt):
            m = difflib.SequenceMatcher(None, ht, lt, autojunk=False)
            return m.ratio() if m.quick_ratio() > 0.8 else 0.0
        t, lid, li = max(((ratio(lt), lid, li) for lid, lt, li in low), key=lambda s: s[0])
        rows.append((hid, t, image_match(hi, li) if t > TEXT_MAYBE else 0.0, lid))
    return rows


def mark(verbose=False):
    from cut import OUT, WORKERS, load_overrides
    ov = load_overrides()
    sittings = defaultdict(list)
    for f in sorted(OUT.glob("*.json")):
        code, y, m = f.stem.split("-")
        sittings[(y, m)].append(f.stem)
    groups = [sorted(v) for v in sittings.values() if len(v) > 1]
    need = sorted({e for g in groups for e in g})
    with ProcessPoolExecutor(WORKERS) as ex:
        feats = dict(ex.map(features, need))
        jobs = [(feats[a], feats[b]) for g in groups for a, b in itertools.combinations(g, 2)]
        rows = [r for rs in ex.map(compare, jobs) for r in rs]
    same, maybe = {}, {}
    for hid, t, i, lid in rows:
        if verbose: print(f"{hid} ~ {lid} text {t:.3f} image {i:.3f}")
        if t >= TEXT_SAME and i >= IMAGE_SAME: same.setdefault(hid, lid)
        elif t >= TEXT_MAYBE or i >= IMAGE_MAYBE: maybe[hid] = lid
    for e in need:
        f = OUT / f"{e}.json"
        data = json.loads(f.read_text("utf8"))
        for q in data["questions"]:
            o = ov.get(e, {}).get("questions", {}).get(str(q["number"]), {})
            q["review"] = [r for r in q["review"] if not r.startswith("almost the same as")]
            q["same_as"] = o["same_as"] if "same_as" in o else same.get(q["id"])
            if q["id"] in maybe and "same_as" not in o:
                q["review"].append(f"almost the same as {maybe[q['id']]}, not marked as a duplicate")
        f.write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n", "utf8", newline="\n")
    return same, maybe


if __name__ == "__main__":
    s, m = mark(verbose=True)
    print(len(s), "same,", len(m), "close")
