"""Cut every question out of every exam: data/pdf/*.pdf -> data/questions/*.json. See README.md."""
import argparse
import json
import os
import re
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
from pagelib import HEB, SCALE, open_pages

ROOT = Path(__file__).resolve().parents[2]
PDF, OUT = ROOT / "data/pdf", ROOT / "data/questions"
AIR = 3.0            # white kept around the content
FAMILY_WIDTHS = (371.0, 458.0, 487.0)   # body column widths of the three page layouts
WORKERS = max(1, (os.cpu_count() or 4) - 4)

FOOTER = re.compile(r"המשךבעמוד|המשךמעבר|מעברלדף")
PAGE_NO = re.compile(r"^-\d+-$")
STOP = re.compile(r"^פרק(ראשון|שני|שלישי|רביעי)|^בהצלחה|^זכותהיוצרים|^איןלהעתיק|^השאלות$"
                  r"|^(ענה|ענו|עליךלענות|ישלענות)על.*השאלות\d")
SMALL_FRACTION = re.compile(r"(33|66)(?=\D|$)")


class Finder:
    def __init__(self, exam_id, pages, override):
        self.id, self.pages, self.ov = exam_id, pages, override
        self.review, self.furniture = {}, {}
        self.body = [p for p in pages[1:] if p.has_text and p.index not in override.get("skip_pages", [])]

    # ---- numbers, frame, column -------------------------------------------------------------
    def numbers(self):
        """The question numbers are digits alone in the right gutter, with one right edge, running 1..N."""
        cand = []
        for p in self.body:
            for c in p.chars:
                if c.text not in "123456789" or c.x1 < 0.6 * p.w:
                    continue
                row = [o for o in p.chars if o is not c and abs(o.base - c.base) < 6]
                if any(o.x0 > c.x1 - 0.5 and o.text != "." for o in row):
                    continue
                left = [o for o in row if o.x1 < c.x0 + 0.5 and o.text != "."]
                near = max((o.x1 for o in left), default=0)
                if near and c.x0 - near < 5:
                    continue
                dots = [o for o in row if o.text == "." and -1 < c.x0 - o.x1 < 5 or o.text == "." and -1 < o.x0 - c.x1 < 4]
                cand.append((p, c, dots[:1], near))
        best = []
        for _, ref, _, _ in cand:
            seq, want = [], 1
            for t in cand:
                if abs(t[1].x1 - ref.x1) < 4 and t[1].text == str(want):
                    seq.append(t); want += 1
            if len(seq) > len(best):
                best = seq
        return best

    def frame(self, nums):
        right = float(np.median([c.x1 for _, c, _, _ in nums]))
        body = float(np.median([near for *_, near in nums if near > right - 45]))
        lefts = []
        for p in self.body:
            hdr = [l for l in p.lines if l.base < 0.2 * p.h and "מתמטיקה," in l.squeezed]
            if hdr:
                y = hdr[0]
                box = p.ink_box(0, y.y0 - 1, p.w * .5, y.y1 + 3)
                lefts.append(min(c.x0 for c in y.chars) if box is None else box[0])
        left = float(np.median(lefts))
        # The header gives the left margin, a few points off now and then: use the layout family's width.
        for width in FAMILY_WIDTHS:
            if -11 < body - left - width < 3:
                left = body - width
        return left, body, right

    # ---- page furniture -----------------------------------------------------------------------
    def limits(self, p):
        """Top and bottom of the area that can hold questions."""
        top, bottom = 0.0, p.h
        head = [l.base for l in p.lines if l.base < 0.2 * p.h and "מתמטיקה," in l.squeezed]
        for l in p.lines:
            t = l.squeezed
            if head and abs(l.base - head[0]) < 17 and (l.base == head[0] or PAGE_NO.search(t)
                                                          or l.base > head[0] and len(t) < 8 and l.x1 < .6 * p.w and HEB.search(t)):
                top = max(top, l.y1)
        # the rule under the header
        for a, b in p.bands(top - 2, min(p.h, top + 30)):
            box = p.ink_box(0, a, p.w, b)
            if a < top + 9 and b - a < 2.5 and box and box[0] < self.L + 14 and box[2] - box[0] > 80:
                top = max(top, b)
        return top + 0.5, bottom

    def erase_footer(self, p):
        """Take 'continued on page N' (with its arrow), the corner code and crop marks out of the ink map.
        A last line of text may share rows with them, so they are boxes, not a cut-off height."""
        boxes = []
        for l in p.lines:
            if l.base > 0.55 * p.h and FOOTER.search(l.squeezed):
                cs = sorted(l.chars, key=lambda c: c.x0)
                run = [cs[0]]
                for c in cs[1:]:
                    if c.x0 - run[-1].x1 > 14: break
                    run.append(c)
                x0, x1 = run[0].x0, max(c.x1 for c in run)
                y0, y1 = min(c.y0 for c in run), max(c.y1 for c in run)
                arrow = p.ink_box(x0 - 16, y0 - 9, x0 - .3, y1 + 9)       # the triangle, taller than the text
                if arrow: x0, y0, y1 = arrow[0], min(y0, arrow[1]), max(y1, arrow[3])
                boxes.append([x0 - .7, y0 - .7, x1 + .7, y1 + .7])
            if l.base > 0.9 * p.h:
                cs = [c for c in l.chars if c.x0 > self.B and c.text.isdigit()]
                if len(cs) == 2:
                    boxes.append([min(c.x0 for c in cs) - 1, min(c.y0 for c in cs) - 1, max(c.x1 for c in cs) + 1, max(c.y1 for c in cs) + 1])
        n, _, st, _ = cv2.connectedComponentsWithStats(p.ink.astype(np.uint8))
        for x, y, w, h, _ in st[1:] / SCALE:
            if 7 < w < 10 and 7 < h < 10 and (x + w < self.L + 2 or x > self.R - 6) and (y < .15 * p.h or y > .75 * p.h):
                boxes.append([x - .3, y - .3, x + w + .3, y + h + .3])
        for b in boxes:
            p.ink[int(b[1] * SCALE):int(np.ceil(b[3] * SCALE)), max(0, int(b[0] * SCALE)):int(np.ceil(b[2] * SCALE))] = False
        return boxes

    def run(self):
        nums = self.numbers()
        if not nums:
            raise RuntimeError("no question numbers found")
        L, B, R = self.frame(nums)
        self.L, self.B, self.R = L, B, R
        qs, excluded = [], []
        chapter, titles, instr = 0, {}, []
        current, in_head = None, False
        for p in self.body:
            self.furniture[p.index] = self.erase_footer(p)
            top, bottom = self.limits(p)
            # crop marks: lone crosses outside the frame
            bands = p.bands(top, bottom, max(0, L - 12), min(p.w, R + 6))
            marks = [(i, c, dots) for i, (pg, c, dots, _) in enumerate(nums) if pg is p]
            rows = []
            for a, b in bands:
                if rows and a - rows[-1][1] < 0.6: rows[-1][1] = b
                else: rows.append([a, b])
            rows = self.join_tall_first_lines(p, rows, marks)
            part = None
            for a, b in rows:
                here = [l for l in p.lines if l.y1 > a + .3 and l.y0 < b - .3 and not FOOTER.search(l.squeezed)]
                num = [m for m in marks if a - .5 <= (m[1].y0 + m[1].y1) / 2 <= b + .5]
                stop = [l for l in here if self.is_stop(l, num)]
                if num:
                    if stop: self.flag(num[0][0], "heading or instructions share rows with the question")
                    if len(num) > 1: self.flag(num[0][0], "two question numbers in one block of rows")
                    if current is not None and part is not None and num[0][1].y0 - a > 22:
                        self.flag(num[0][0], "content starts well above the question number")
                    current = num[0][0]
                    while len(qs) <= current: qs.append(None)
                    part = {"page": p.index, "y0": a, "y1": b}
                    qs[current] = {"number": current + 1, "chapter": chapter, "parts": [part], "num": num[0]}
                    in_head = False
                elif stop:
                    current, part = None, None
                    for l in sorted(here, key=lambda l: l.base):
                        t = l.squeezed
                        if l not in stop:       # second line of a heading, set tight against its neighbours
                            if in_head and len(t) > 4 and HEB.search(t) and not t.strip("()⅓⅔0123456789").startswith("נקודות"):
                                titles[chapter] += " " + self.clean(p, l)
                            continue
                        if re.match(r"פרק", t) or (l.x1 > R - 8 and self.is_topic(l)):
                            chapter += 1; titles[chapter] = self.clean(p, l); in_head = True
                        elif self.is_instruction(t):
                            instr.append(self.clean(p, l)); in_head = False
                        elif not re.match(r"בהצלחה|זכות|אין|השאלות", t):
                            if instr and not in_head: instr.append(self.clean(p, l))
                    excluded.append((p.index, a, b))
                elif current is not None:
                    if part is None:
                        part = {"page": p.index, "y0": a, "y1": b}
                        qs[current]["parts"].append(part)
                    part["y1"] = b
                else:
                    text = [l for l in here if HEB.search(l.text)]
                    if in_head and text and chapter and len(text[0].squeezed) > 4:
                        titles[chapter] += " " + self.clean(p, text[0])
                    excluded.append((p.index, a, b))
        return self.finish(qs, titles, instr, excluded)

    def join_tall_first_lines(self, p, rows, marks):
        """A numerator or exponent may float above the line that holds the question number."""
        out = []
        for a, b in rows:
            num = any(a - .5 <= (m[1].y0 + m[1].y1) / 2 <= b + .5 for m in marks)
            while num and out:
                u, v = out[-1]
                words = any(HEB.search(c.text) for c in p.chars if c.y0 < v and c.y1 > u and c.x1 > self.L)
                before = u - out[-2][1] if len(out) > 1 else 99
                if words or a - v > 6 or a - v >= before or v - u > 25: break
                a = u; out.pop()
            out.append([a, b])
        return out

    def is_topic(self, l):
        t = l.squeezed
        return len(t) < 40 and not re.search(r"[.!]|שים|שימו|ענה|ענו", t)

    def is_instruction(self, t):
        return bool(re.search(r"^(ענה|ענו|עליך|יש|שים|שימו|אםתענה|אםתענו|לכלשאלה)", t))

    def is_stop(self, l, num):
        if num and any(c is num[0][1] for c in l.chars):
            return False
        t = l.squeezed
        if STOP.search(t) or re.match(r"בה?צלחה", t):
            return True
        return l.x1 > self.B + 8 and l.x1 > self.R - 12 and len(t) > 4 and not num

    def flag(self, i, why):
        r = self.review.setdefault(i, [])
        if why not in r: r.append(why)

    def clean(self, p, l):
        """Line text, with the stacked third put back: '33 נקודות' -> '33⅓ נקודות'."""
        t = l.text
        t = re.sub(r"\s+([,.:;!)])", r"\1", t).replace("( ", "(")
        t = re.sub(r"(\d)\s*[-–]\s*\.(\d)", r"\1-\2.", t)
        t = re.sub(r"([-–])([,.])(\d)", r"\1\3\2", t)
        t = re.sub(r"\b([36]) ([36])\b", r"\1\2", t)
        t = re.sub(r"(\d) *([-–]) *(\d)", r"\1\2\3", t)
        t = re.sub(r"השאלות(?=\d)", "השאלות ", t)
        t = re.sub(r"^(שים לב) ?0", r"\1!", t)
        t = t.replace("הראשו נ", "הראשונ")          # loose kerning in two exams
        t = SMALL_FRACTION.sub(lambda m: m.group(1) + ("⅓" if m.group(1) == "33" else "⅔"), t)
        return re.sub(r"\s+", " ", t).strip()

    # ---- segments -----------------------------------------------------------------------------
    def finish(self, qs, titles, instr, excluded):
        L, B, R = self.L, self.B, self.R
        out = []
        for i, q in enumerate(qs):
            _, c, dots = q["num"]
            segs = []
            for part in q["parts"]:
                p = self.pages[part["page"]]
                y0, y1 = part["y0"], part["y1"]
                isnum = part is q["parts"][0]
                # ink on the number's own rows without the number, elsewhere everything
                nb = None
                if isnum:
                    g = [c] + dots
                    nb = [min(o.x0 for o in g) - .7, min(o.y0 for o in g) - .7, max(o.x1 for o in g) + .7, max(o.y1 for o in g) + .7]
                    keep = p.ink[int(nb[1] * SCALE):int(np.ceil(nb[3] * SCALE)), int(nb[0] * SCALE):int(np.ceil(nb[2] * SCALE))].copy()
                    p.ink[int(nb[1] * SCALE):int(np.ceil(nb[3] * SCALE)), int(nb[0] * SCALE):int(np.ceil(nb[2] * SCALE))] = False
                box = p.ink_box(max(0, L - 12), y0, min(p.w, R + 6), y1)
                room = self.room(p, box[1], box[3]) if box else None
                if isnum:
                    p.ink[int(nb[1] * SCALE):int(np.ceil(nb[3] * SCALE)), int(nb[0] * SCALE):int(np.ceil(nb[2] * SCALE))] = keep
                if box is None:
                    self.flag(i, "empty segment"); continue
                x0, x1 = min(L, box[0]) - AIR, max(B, box[2]) + AIR
                rect = [max(0, x0), box[1] - min(AIR, room[0]), min(p.w, x1), box[3] + min(AIR, room[1])]
                for f in self.furniture[p.index]:
                    if box[3] <= f[1]: rect[3] = min(rect[3], max(f[1], box[3] + .5))
                if box[0] < L - 4: self.flag(i, "content reaches left of the column")
                if box[2] > B + 4: self.flag(i, "content reaches right of the column")
                masks = []
                if nb and nb[0] < rect[2]:
                    masks.append([max(nb[0], rect[0]), max(nb[1], rect[1]), min(nb[2], rect[2]), min(nb[3], rect[3])])
                for f in self.furniture[p.index]:
                    m = [max(f[0], rect[0]), max(f[1], rect[1]), min(f[2], rect[2]), min(f[3], rect[3])]
                    if m[2] - m[0] > .2 and m[3] - m[1] > .2: masks.append(m)
                segs.append({"page": p.index, "column": rnd([L, B]), "rect": rnd(rect), "masks": [rnd(m) for m in masks]})
            ov = self.ov.get("questions", {}).get(str(i + 1), {})
            if "segments" in ov: segs = ov["segments"]
            rev = self.review.get(i, [])
            rev = ov.get("review", rev)
            out.append({"id": f"{self.id}-q{i+1}", "number": i + 1, "chapter": q["chapter"],
                        "chapter_title": self.title(titles.get(q["chapter"], "")), "points": "33⅓",
                        "segments": segs, "review": list(rev), "same_as": None})
        return {"schema": 1, "exam_id": self.id, "instructions": self.ov.get("instructions", "\n".join(instr)), "questions": out}

    def title(self, t):
        t = re.sub(r"\s*\([^)]*קודות\s*\)?", "", t)
        t = t.replace("פינקציות", "פונקציות")       # misprint in two exams
        return re.sub(r"\s+", " ", t).strip(" ,")

    def room(self, p, y0, y1):
        """White rows above and below, so the air never runs into a neighbour."""
        a, b = max(0, self.L - 12), min(p.w, self.R + 6)
        up = p.bands(max(0, y0 - AIR - 1), y0 - .01, a, b)
        dn = p.bands(y1 + .01, min(p.h, y1 + AIR + 1), a, b)
        return (y0 - up[-1][1] if up else AIR, dn[0][0] - y1 if dn else AIR)


def rnd(v): return [round(float(x), 2) for x in v]


def load_overrides():
    f = Path(__file__).parent / "overrides.json"
    return json.loads(f.read_text("utf8")) if f.exists() else {}


def cut_exam(job):
    exam_id, override = job
    try:
        doc, pages = open_pages(PDF / f"{exam_id}.pdf")
        f = Finder(exam_id, pages, override)
        res = f.run()
        meta = {"frame": [f.L, f.B, f.R], "type": type_size(pages, res)}
        return exam_id, res, meta, None
    except Exception as e:
        import traceback
        return exam_id, None, None, traceback.format_exc(limit=-1)


def type_size(pages, res):
    """Median height of full-height Hebrew letters inside the cuts, in points."""
    hs = []
    for q in res["questions"]:
        for s in q["segments"]:
            x0, y0, x1, y1 = s["rect"]
            hs += [c.y1 - c.y0 for c in pages[s["page"]].chars
                   if c.text in "\u05d4\u05d7\u05ea\u05d3\u05e8\u05dd\u05d1\u05db" and y0 <= c.y0 and c.y1 <= y1 and x0 <= c.x0 and c.x1 <= x1]
    return float(np.median(hs)) if hs else 0.0


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("exams", nargs="*", help="exam ids; default all")
    ap.add_argument("--sizes", action="store_true", help="print the type size table")
    a = ap.parse_args()
    t0 = time.time()
    ids = a.exams or [e["id"] for e in json.loads((ROOT / "data/manifest.json").read_text("utf8"))["exams"]]
    ov = load_overrides()
    OUT.mkdir(parents=True, exist_ok=True)
    done, sizes = {}, {}
    with ProcessPoolExecutor(WORKERS) as ex:
        for eid, res, meta, err in ex.map(cut_exam, [(i, ov.get(i, {})) for i in ids]):
            if err: print("FAILED", eid, err.strip().splitlines()[-1]); continue
            done[eid] = res; sizes[eid] = meta
    for eid, res in done.items():
        (OUT / f"{eid}.json").write_text(json.dumps(res, ensure_ascii=False, indent=1) + "\n", "utf8")
    if not a.exams:
        import same
        same.mark()
    for eid, res in done.items():
        L, B, R = sizes[eid]["frame"]; h = sizes[eid]["type"]
        if a.sizes:
            print(f"{eid} n={len(res['questions'])} col {L:.1f}-{B:.1f} w={B-L:.1f} num={R:.1f} letter={h:.2f} rel={1000*h/(B-L):.2f}")
    rel = [1000 * m["type"] / (m["frame"][1] - m["frame"][0]) for m in sizes.values()]
    print(f"{len(done)} exams, {sum(len(r['questions']) for r in done.values())} questions, "
          f"{sum(bool(q['review']) for r in done.values() for q in r['questions'])} flagged, "
          f"type/column x1000: median {np.median(rel):.2f}, {min(rel):.2f}-{max(rel):.2f}, {time.time()-t0:.0f}s")


if __name__ == "__main__":
    main()
