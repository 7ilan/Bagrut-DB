"""Automatic check of data/questions against the PDFs. Exit code 1 if anything is wrong. See README.md."""
import json
import re
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
from cut import OUT, PDF, ROOT, WORKERS
from pagelib import HEB, SCALE, open_pages

Q_KEYS = {"id", "number", "chapter", "chapter_title", "points", "segments", "review", "same_as"}
S_KEYS = {"page", "column", "rect", "masks"}
# Everything on a question page that may stay outside the cuts.
FURNITURE = re.compile(
    r"מתמטיקה,|נספח$|^-\d+-$|^\d+-?$|המשך(בעמוד|מעבר)|^השאלות$|^פרק(ראשון|שני|שלישי|רביעי)|נקודות\)?\.?$|^בה?צלחה"
    r"|זכותהיוצרים|איןלהעתיק|^(ענה|ענו)על.*השאלות\d|^עליךלענות|^(שים|שימו)לב|^אםתענ[הו]על|הסבראתכלפעולותיך|חוסרפירוט"
    r"|^ענועל.{2,6}מ.{4,8}הסעיפים|הראשונותבמחברת|שבמחברת(כם|ך)\.$|שיםלב:סעיף|^ו?שלפונקציות(שורש,|רציונליות|טריגו)"
    r"|^(גאומטריהאנליטית|וקטורים|מספריםמרוכבים|פ[וי]נקציותמעריכיותולוגריתמיות)$|תיבדקרק|ייבדקו")


def expected(data):
    """How many questions the instructions speak of: the highest number in "השאלות 6-8"."""
    said = [int(n) for m in re.findall(r"השאלות (\d+)[-–](\d+)", data["instructions"]) for n in m]
    words = {"חמש": 5, "שש": 6, "שבע": 7, "שמונה": 8}
    whole = re.search(r"בשאלון זה (חמש|שש|שבע|שמונה) שאלות", data["instructions"])
    return max(said, default=words[whole[1]] if whole else 0)


def inside(c, r, pad=0.0):
    return r[0] - pad <= c.x0 and c.x1 <= r[2] + pad and r[1] - pad <= c.y0 and c.y1 <= r[3] + pad


def apart(c, r):
    return c.x1 <= r[0] or c.x0 >= r[2] or c.y1 <= r[1] or c.y0 >= r[3]


def hit_box(l, x, y):
    """A piece of the 'continued on page N' line or its arrow, which a masked rect may have cut."""
    return "המשךבעמוד" in l.squeezed and min(c.x0 for c in l.chars) - 20 < x < 180 and l.y0 - 8 < y < l.y1 + 8


def check(exam_id):
    bad = []
    def say(m): bad.append(f"{exam_id}: {m}")
    f = OUT / f"{exam_id}.json"
    if not f.exists():
        return [f"{exam_id}: no question file"], 0
    data = json.loads(f.read_text("utf8"))
    qs = data["questions"]
    if data.get("schema") != 1 or data.get("exam_id") != exam_id or set(data) != {"schema", "exam_id", "instructions", "questions"}:
        say("bad top level")
    if len(data["instructions"]) < 30: say("instructions missing")
    if [q["number"] for q in qs if q.get("small", {}).get("n", 1) == 1] != list(range(1, expected(data) + 1)):
        say(f"numbers {[q['number'] for q in qs]}, instructions speak of {expected(data)}")
    if [q["chapter"] for q in qs] != sorted(q["chapter"] for q in qs) or qs[0]["chapter"] != 1:
        say("chapters out of order")
    _, pages = open_pages(PDF / f"{exam_id}.pdf")
    cols = [s["column"] for q in qs for s in q["segments"]]      # one page may stand a little to the side
    if max(c[0] for c in cols) - min(c[0] for c in cols) > 24 or len({round(c[1] - c[0]) for c in cols}) != 1: say("column is not one for the exam")
    rects, last = {}, (0, 0)
    for q in qs:
        n, small = q["number"], q.get("small")      # one of the small questions that small.py made
        if small: n = f"{n}-{small['n']}"
        if set(q) - {"small"} != Q_KEYS or q["id"] != f"{exam_id}-q{n}" or not q["segments"]: say(f"q{n} schema")
        if len(q["chapter_title"]) < 5 or re.search("[\ufffdA-Za-z]", q["chapter_title"]): say(f"q{n} chapter title {q['chapter_title']!r}")
        shown_number = False
        for s in q["segments"]:
            if set(s) - {"letter"} != S_KEYS: say(f"q{n} segment schema")
            p, r = pages[s["page"]], s["rect"]
            rects.setdefault(p.index, []).append(r)
            if not (0 <= s["column"][0] < s["column"][1] <= p.w): say(f"q{n} column outside page")
            if not (0 <= r[0] < r[2] <= p.w + .1 and 0 <= r[1] < r[3] <= p.h + .1): say(f"q{n} rect outside page")
            if (p.index, r[1]) < last and not (small and s["masks"]): say(f"q{n} overlaps the one before")
            last = (p.index, r[3])
            if r[3] - r[1] < 40 and not small: say(f"q{n} has a very short segment")
            def masked(c):      # the part of the glyph that is inside the rect is masked
                v = [max(c.x0, r[0]), max(c.y0, r[1]), min(c.x1, r[2]), min(c.y1, r[3])]
                return any(m[0] <= v[0] + .1 and m[1] <= v[1] + .1 and v[2] <= m[2] + .1 and v[3] <= m[3] + .1 for m in s["masks"])
            cut = [c for c in p.chars if not masked(c) and not inside(c, r, .6) and not apart(c, r)]
            if cut: say(f"q{n} edge cuts {''.join(c.text for c in cut)!r} at {cut[0].x0:.1f},{cut[0].y0:.1f}-{cut[0].x1:.1f},{cut[0].y1:.1f} rect {r}")
            a, b, l, rr = int(np.ceil(r[1] * SCALE)), int(r[3] * SCALE), int(np.ceil(r[0] * SCALE)), int(r[2] * SCALE)
            sub = p.ink[a:b, l:rr].copy()
            for m in s["masks"]:
                if not (r[0] <= m[0] < m[2] <= r[2] and r[1] <= m[1] < m[3] <= r[3]): say(f"q{n} mask outside rect")
                foot = [c for l_ in p.lines if re.search(r"המשך(בעמוד|מעבר)", l_.squeezed) for c in l_.chars if c.x1 < p.w * .4]
                hit = "".join(c.text for c in p.chars if not apart(c, m) and c not in foot)
                if hit.strip(".") not in ("", str(n)) and sorted(hit) != sorted(re.sub(r"\s", "", q["chapter_title"])) and not small: say(f"q{n} mask covers {hit!r}")
                sub[int(m[1] * SCALE) - a:int(np.ceil(m[3] * SCALE)) - a, max(0, int(m[0] * SCALE) - l):int(np.ceil(m[2] * SCALE)) - l] = False
            for name, e in (("top", sub[0]), ("bottom", sub[-1]), ("left", sub[:, 0]), ("right", sub[:, -1])):
                if e.any(): say(f"q{n} ink on the {name} edge")
            col = s["column"]
            for c in p.chars:       # a lone digit right of the text that is still visible
                if c.text == str(n) and c.x0 > col[1] + 8 and inside(c, r) and not any(not apart(c, m) for m in s["masks"]):
                    shown_number = True
            for l_ in p.lines:
                cs = [c for c in l_.chars if inside(c, r)]
                t = l_.squeezed
                if len(cs) == len(l_.chars) and not any(not apart(cs[-1], m) for m in s["masks"]) and re.search(r"המשךבעמוד|זכותהיוצרים|^פרק(ראשון|שני|שלישי|רביעי)|מתמטיקה,|^בהצלחה|^ענ[הו]על(שלוש|שתיים|אחת|שתי)", t):
                    say(f"q{n} contains furniture {t[:30]!r}")
        if shown_number: say(f"q{n} number still visible")
        if q["same_as"]:
            o, k = q["same_as"].rsplit("-q", 1)
            if o.split("-")[1:] != exam_id.split("-")[1:] or o == exam_id:
                say(f"q{n} same_as {q['same_as']}")
    # what is left on the pages
    for i, p in enumerate(pages):
        if i < min(rects) or not p.has_text: continue
        text = " ".join(l.squeezed for l in p.lines)            # behind the last question: formulas, drafts, blank paper
        if i > max(rects) and ("מתמטיקה," not in text or re.search(r"נוסחאות|טיוטה|דפימחברת", text)): break
        rs = rects.get(i, [])
        col = qs[0]["segments"][0]["column"]
        rest = p.ink.copy()
        for r in rs:
            rest[int(r[1] * SCALE):int(np.ceil(r[3] * SCALE)), int(r[0] * SCALE):int(np.ceil(r[2] * SCALE))] = False
        head = max([l.y1 for l in p.lines if l.base < 0.2 * p.h and "מתמטיקה," in l.squeezed], default=0) + 4
        for l in p.lines:
            if l.base < head: continue
            out = [c for c in l.chars if "המשךבעמוד" in l.squeezed and c.x1 < p.w * .4 or all(apart(c, r) for r in rs)]
            for c in out:
                rest[max(0, int(c.y0 * SCALE) - 3):int(c.y1 * SCALE) + 4, max(0, int(c.x0 * SCALE) - 3):int(c.x1 * SCALE) + 4] = False
            if not out: continue
            t = "".join(c.text for c in out)
            words = sorted((c for c in l.chars if HEB.search(c.text)), key=lambda c: -c.x1)
            if words and words[0].x1 > col[1] + 8 and len(l.squeezed) < 40 and not re.search(r"\d", l.squeezed): continue   # a topic heading
            gutter = all(c.x0 > col[1] + 6 for c in out) and re.fullmatch(r"\.?[1-9]\.?", t)
            small = len(t) <= 3 and re.fullmatch(r"[\d]+", t)       # stacked digits of 33⅓
            if not gutter and not small and not FURNITURE.search(l.squeezed) and len(out) > 0:
                say(f"page {i} text outside every cut: {l.text[:50]!r} at y {l.base:.0f}")
        n, _, st, _ = cv2.connectedComponentsWithStats(rest.astype(np.uint8))
        for x, y, w, h, area in st[1:]:
            x, y, w, h = x / SCALE, y / SCALE, w / SCALE, h / SCALE
            if y + h < head + 16 and (y + h < head or h < 2): continue
            if any(hit_box(l, x, y) for l in p.lines): continue
            if 7 < w < 10 and 7 < h < 10 and x < col[0]: continue     # crop marks
            if h < 2 and w > 2.5: continue                              # rules, underlines, fraction bars
            if max(w, h) < 3 or x + w < col[0] - 1 or x > col[1] + 25: continue
            say(f"page {i} ink outside every cut at {x:.0f},{y:.0f} size {w:.0f}x{h:.0f}")
    return bad, len(qs)


def main():
    sys.stdout.reconfigure(encoding="utf8")
    t0 = time.time()
    ids = sys.argv[1:] or [e["id"] for e in json.loads((ROOT / "data/manifest.json").read_text("utf8"))["exams"]]
    with ProcessPoolExecutor(WORKERS) as ex:
        res = list(ex.map(check, ids))
    bad = [b for r, _ in res for b in r]
    print("\n".join(bad))
    print(f"{len(ids)} exams, {sum(n for _, n in res)} questions, {len(bad)} problems, {time.time() - t0:.0f}s")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
