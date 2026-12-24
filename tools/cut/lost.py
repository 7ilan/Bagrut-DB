"""Looks for what a cut may have lost or kept by mistake: words on an exam page that no question holds, and squared
answer paper inside a question. Usage: python tools/cut/lost.py [exam_id ...]"""
import json
import re
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

from pagelib import SCALE, HEB, open_pages

ROOT = Path(__file__).resolve().parents[2]
# Known page furniture, headings and instructions.
KNOWN = re.compile(r"מתמטיקה|המשך|בהצלחה|זכותהיוצרים|איןלהעתיק|לכלשאלה|נקודות|נקודה|שי[מם]|ייבדק|במחברת|הסב[יר]|עלוללגרום|לפסילת|כתבו?את|כתובאת"
                   r"|תלישת|פרק|אלגברה|טריגונומ|הסתברות|סטטיסטיק|אינטגרלי|גי?אומטרי|הנדס|סדרות|וקטורים|אשכול|מרוכבים|גדילהודעיכה|פונקציות|נספח"
                   r"|ענו?העל|ענועל|מותרלענות|שאלותכרצונ|תשובהמלאה|המחברת|נוסח|טיוטה|דפי|מקוםל|לתשובות|עמוד|השאלות\d")


def look(exam_id):
    data = json.loads((ROOT / "data/questions" / f"{exam_id}.json").read_text(encoding="utf-8"))
    _, pages = open_pages(ROOT / "data/pdf" / f"{exam_id}.pdf")
    boxes, out = {}, []
    for q in data["questions"]:
        for s in q["segments"]: boxes.setdefault(s["page"], []).append((q["id"], s["rect"], s["masks"]))
    first, last = min(boxes), max(boxes)
    for p in pages[first:last + 1]:
        mine = boxes.get(p.index, [])
        for l in p.lines:
            if sum(1 for c in l.chars if HEB.search(c.text)) < 5 or KNOWN.search(l.squeezed): continue
            x, y = (l.x0 + l.x1) / 2, (l.y0 + l.y1) / 2
            if any(r[1] <= y <= r[3] and r[0] <= x <= r[2] for _, r, _ in mine): continue
            if mine and p.index == first and y < min(r[1] for _, r, _ in mine): continue
            out.append(f"{exam_id} p{p.index} y{y:.0f} words outside: {l.squeezed[:60]}")
        ink = p.gray < 245
        for i, r, masks in mine:
            part = ink[int(r[1] * SCALE):int(r[3] * SCALE), int(r[0] * SCALE):int(r[2] * SCALE)]
            foot = part[-int(5 * SCALE):].mean(axis=0) > .42        # upright lines at the end, evenly spaced
            at = np.where(np.diff(foot.astype(np.int8)) == 1)[0] / SCALE
            gap = np.diff(at)
            n = int((abs(gap - np.median(gap)) < 1).sum()) if len(gap) > 10 else 0
            if n >= 12 and 9 < np.median(gap) < 24: out.append(f"{i} squared paper at the end? {n} squares")
    return out


if __name__ == "__main__":
    ids = sys.argv[1:] or sorted(f.stem for f in (ROOT / "data/questions").glob("*.json"))
    with ProcessPoolExecutor(8) as ex:
        for r in ex.map(look, ids, chunksize=4):
            for line in r: print(line)
