"""Finds the part of each official solution that answers one question, and writes it to data/solutions.json as `parts`.

    python tools/cut/answers.py                 # all files
    python tools/cut/answers.py --sheets DIR    # also draws the parts on the pages, to look at

Files with final answers are ruled tables, read right table first; a section without a number goes on with the question
before it. Full solutions have headings; the reprint of the question before the answer is left out.
Exit code 1 if a question of the exam has no part.
"""
import json
import re
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import pdfplumber

sys.path.insert(0, str(Path(__file__).parent))
from pagelib import SCALE, open_pages  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SHOWN = 480.0       # points of width given to an answer, so that its type is as large as that of the question above it
MARGIN = 8.0        # white beside the answer


def rules(pl):
    """Horizontal rules as (y, x0, x1) with touching pieces joined, and vertical ones as (x, y0, y1)."""
    hs, vs = [], []
    for o in pl.lines + pl.rects:
        w, h = o["x1"] - o["x0"], o["bottom"] - o["top"]
        if h < 1.5 and w > 8: hs.append(((o["top"] + o["bottom"]) / 2, o["x0"], o["x1"]))
        if w < 1.5 and h > 4: vs.append(((o["x0"] + o["x1"]) / 2, o["top"], o["bottom"]))
    hs.sort()
    rows = []
    for y, a, b in hs:
        for r in rows:
            if abs(r[0] - y) < 1.5 and a <= r[2] + 2 and b >= r[1] - 2:
                r[1], r[2] = min(r[1], a), max(r[2], b)
                break
        else:
            rows.append([y, a, b])
    return rows, vs


def tables(page, pl):
    """(x0, x1, [section tops and bottoms]) from right to left; the header row is left out."""
    rows, vs = rules(pl)
    found = []
    for y, a, b in rows:
        if b - a < 150: continue
        if not any(abs(x - a) < 3 and y1 > y + 5 and y0 < y + 40 for x, y0, y1 in vs) and \
           not any(abs(t[0] - a) < 4 and abs(t[1] - b) < 4 for t in found):
            continue
        for t in found:
            if abs(t[0] - a) < 4 and abs(t[1] - b) < 4:
                t[2].append(y)
                break
        else:
            found.append([a, b, [y]])
    out = []
    for a, b, ys in found:
        heads = [l for l in page.lines if any(c.x0 >= a and c.x1 <= b for c in l.chars)
                 and "התשובההנכונה" in re.sub(r"\s", "", l.text) and ys[0] < l.base < ys[0] + 45]
        if not heads: continue
        ends = [y1 for x, y0, y1 in vs if a - 3 <= x <= b + 3 and y0 > ys[0] - 3]
        ys = sorted(ys)
        if max(ends) > ys[-1] + 5: ys.append(max(ends))
        head = heads[0].base
        ys = [y for y in ys if y > head]
        out.append((a, b, list(zip(ys, ys[1:]))))
    return sorted(out, key=lambda t: -t[1])


def number_of(page, a, b, top, bottom):
    cs = [c for c in page.chars if c.x0 > b - 26 and c.x1 < b and top < c.base < bottom and c.base < top + 24]
    m = re.fullmatch(r"\.?(\d)\.?", "".join(c.text for c in sorted(cs, key=lambda c: c.x0)))
    return int(m[1]) if m else None


def split(page, a, b, sections):
    """One file has no rule between two questions: a second number further down opens its own section."""
    for top, bottom in sections:
        n = number_of(page, a, b, top, bottom)
        for l in page.lines:
            cs = [c for c in l.chars if c.x0 > b - 26 and c.x1 < b]
            if n and top + 24 < l.base < bottom and re.fullmatch(rf"\.?{n + 1}\.?", "".join(c.text for c in sorted(cs, key=lambda c: c.x0))):
                yield top, l.base - 13
                top, n = l.base - 13, n + 1
        yield top, bottom


def from_tables(pages, plumb, shown):
    parts, now = {}, None
    for i in shown:
        for a, b, sections in tables(pages[i], plumb.pages[i]):
            for top, bottom in split(pages[i], a, b, sections):
                n = number_of(pages[i], a, b, top, bottom)
                if n is not None: now = n
                ink = pages[i].ink_box(a + 2, top + 2, b - 2, bottom - 2)
                if now is None or ink is None: continue
                # The rule between the two columns is ink from top to bottom, so the height comes from the text and drawings.
                y0, y1 = content(pages[i], plumb.pages[i], a, b, top, bottom)
                if y1 <= y0: continue
                parts.setdefault(now, []).append(part(i, a + 2, max(top + 1.5, y0 - 5), b - 1.5, min(bottom - 1.5, y1 + 5), b))
    return parts


def content(page, pl, a, b, top, bottom):
    divider = [x for x, y0, y1 in rules(pl)[1] if a + 20 < x < b - 20 and y1 > top and y0 < bottom]
    # The divider is the vertical rule nearest the numbers.
    d = max(divider) if divider else b - 60
    boxes = [page.ink_box(l, top + 2, r, bottom - 2) for l, r in ((a + 2, d - 1.5), (d + 1.5, b - 2))]
    boxes = [x for x in boxes if x]
    return (min(x[1] for x in boxes), max(x[3] for x in boxes)) if boxes else (0, 0)


def part(page, x0, y0, x1, y1, right):
    r = lambda v: round(v, 2)
    right = max(right, x1) + MARGIN
    return {"page": page, "column": [r(min(x0, right - SHOWN)), r(right)], "rect": [r(x0), r(y0), r(x1), r(y1)], "masks": []}


def answer_heading(t):
    """The number in "תשובה לשאלה 3". A few files have the letters of hidden text mixed into it."""
    digits = re.findall(r"\d", t)
    if not 7 <= len(t) <= 27 or len(digits) != 1 or t.startswith("המשך") or t[0].isdigit(): return None
    def inside(word):
        rest = iter(t)
        return all(c in rest for c in word)
    n = digits[0]
    return int(n) if t.endswith("לשאלה" + n) or any(inside(w + n) for w in ("תשובהלשאלה", "פתרוןלשאלה", "פתרוןשאלה")) else None


# Headings that hidden text makes unreadable: (exam, page) -> question and height of the answer, read by eye.
HEADINGS = {("35006-2014-1", 6): (4, 238), ("35802-2013-8", 7): (6, 297), ("35806-2014-1", 2): (2, 329)}
QUESTION = re.compile(r"^שאלה(\d)")


# Drawings that run over the rule of the table or into the foot of the page: (exam, question) -> new edges of the last part.
EDGES = {("35382-2024-1", 5): {3: 439.8}, ("35581-2021-6", 8): {0: 86.5}, ("35004-2013-6", 4): {3: 837}}


def from_headings(pages, shown, exam_id=""):
    parts, now = {}, None
    for i in shown:
        p = pages[i]
        start, spans = None, []
        lines = [l for l in p.lines if l.base > 45]
        if now is not None: start = min((l.y1 for l in p.lines if l.base < 75 and "-" in l.text and "מתמטיקה" in l.text), default=60) + 3
        end_of_page = min([l.y0 for l in lines if "זכותהיוצרים" in l.squeezed] + [p.h - 20])
        # "Continued on page 7" may stand beside the last line, so it is covered, not cut off. The last one counts:
        # hidden text may hold another higher up.
        mask = None
        for l in [l for l in lines if "המשךבעמוד" in l.squeezed][-1:]:
            end = next((c for c in sorted(l.chars, key=lambda c: c.x0)[1:] if c.text == "/"), None)
            if end: mask = (min(c.x0 for c in l.chars) - 2, l.y0 - 3, end.x1 + 2, l.y1 + 3)
        if mask: p.ink[tuple(slice(int(v * SCALE), int(w * SCALE)) for v, w in ((mask[1], mask[3]), (mask[0], mask[2])))] = False
        for l in lines:
            t = l.squeezed
            if "המשך" in t[:6] and "לשאלה" in t and l.base < 110:
                start = l.y1 + 1
            elif n := answer_heading(t):
                now, start = n, l.y1 + 2
            elif QUESTION.match(t):
                if now is not None and start is not None: spans.append((now, start, l.y0 - 2))
                now = start = None
        if (exam_id, i) in HEADINGS: now, start = HEADINGS[exam_id, i]
        if now is not None and start is not None: spans.append((now, start, end_of_page - 1))
        for n, a, b in spans:
            box = p.ink_box(20, a, p.w - 20, b)
            if not box: continue
            q = part(i, box[0] - 3, max(a, box[1] - 5), box[2] + 3, min(b, box[3] + 5), box[2] + 3)
            r = q["rect"]
            if mask and mask[0] < r[2] and mask[2] > r[0] and mask[1] < r[3] and mask[3] > r[1]:
                q["masks"] = [[round(v, 2) for v in mask]]
            parts.setdefault(n, []).append(q)
    # One right edge for all pages of a file keeps the lines in one place.
    edge = max((s["rect"][2] for ps in parts.values() for s in ps), default=0)
    left = min((s["rect"][0] for ps in parts.values() for s in ps), default=0)
    for s in (s for ps in parts.values() for s in ps):
        s["column"] = [round(min(left - MARGIN, edge + MARGIN - SHOWN), 2), round(edge + MARGIN, 2)]
    return parts


def judge(pages):
    """Kind of a file and the pages to show, for files nobody looked at yet. Files with answers to three versions of
    the exam name the version on its first page at least; only version alef is that of the archived exam."""
    text = [re.sub(r"\s", "", " ".join(l.squeezed for l in p.lines)) for p in pages]
    table = ["התשובההנכונה" in t for t in text]
    if not any(table):
        return "full", [0, len(pages) - 1]
    letters = [m[1] if (m := re.search(r"(?:גרסה|גירסה|נוסח)([אבג])(?![א-ת])", t)) else "" for t in text]
    first = table.index(True)
    if not any(letters[first:]):
        return "final-answers", [0, len(pages) - 1]
    if letters[first] != "א": raise RuntimeError(f"version letters {letters}")
    end = next((i for i in range(first, len(pages)) if letters[i] in ("ב", "ג")), len(pages))
    return "final-answers", [first, end - 1]


def one(args):
    s, sheets = args
    path = ROOT / "data/solutions" / f"{s['exam_id']}.pdf"
    doc, pages = open_pages(str(path))
    if "kind" not in s:
        s["kind"], s["show_pages"] = judge(pages)
    shown = range(s["show_pages"][0], s["show_pages"][1] + 1)
    if s["kind"] == "full":
        parts = from_headings(pages, shown, s["exam_id"])
    else:
        with pdfplumber.open(path) as pl:
            parts = from_tables(pages, pl, shown)
    for (exam_id, n), edges in EDGES.items():
        if exam_id == s["exam_id"]:
            for side, v in edges.items(): parts[n][-1]["rect"][side] = v
    if sheets:
        from PIL import Image, ImageDraw
        k, ims = 1.6, []
        for n, ps in sorted(parts.items()):
            crops = []
            for q in ps:
                im = doc[q["page"]].render(scale=k).to_pil().convert("RGB")
                for m in q["masks"]: ImageDraw.Draw(im).rectangle([int(v * k) for v in m], fill="white")
                im = im.crop([int(v * k) for v in q["rect"]])
                crops.append(im)
            W, H = max(c.width for c in crops) + 12, sum(c.height + 8 for c in crops) + 26
            t = Image.new("RGB", (W, H), "#c8d8ff"); ImageDraw.Draw(t).text((4, 4), f"{s['exam_id']} q{n} ({len(ps)})", fill="red")
            y = 22
            for c in crops: t.paste(c, (W - c.width - 6, y)); y += c.height + 8
            ims.append(t)
        if ims:
            sheet = Image.new("RGB", (sum(t.width + 8 for t in ims), max(t.height for t in ims)), "gray"); x = 0
            for t in ims: sheet.paste(t, (x, 0)); x += t.width + 8
            sheet.save(Path(sheets) / f"{s['exam_id']}.png")
    return s["exam_id"], parts, s["kind"], s["show_pages"]


def main():
    sheets = sys.argv[sys.argv.index("--sheets") + 1] if "--sheets" in sys.argv else None
    if sheets: Path(sheets).mkdir(parents=True, exist_ok=True)
    file = ROOT / "data/solutions.json"
    data = json.loads(file.read_text(encoding="utf-8"))
    bad = 0
    with ProcessPoolExecutor(6) as pool:
        done = {r[0]: r[1:] for r in pool.map(one, [(s, sheets) for s in data["solutions"]])}
    for s in data["solutions"]:
        parts, s["kind"], s["show_pages"] = done[s["exam_id"]]
        if "questions" not in s:
            exam = json.loads((ROOT / "data/questions" / f"{s['exam_id']}.json").read_text(encoding="utf-8"))
            s["questions"] = {str(q["number"]): parts[q["number"]][0]["page"] if q["number"] in parts else None for q in exam["questions"]}
        want = sorted(int(n) for n in s["questions"])
        starts = {n: ps[0]["page"] for n, ps in parts.items()}
        problems = []
        if sorted(parts) != want: problems.append(f"found {sorted(parts)}, wanted {want}")
        if s["kind"] != "full":
            problems += [f"q{n} on page {starts[n]}, expected {s['questions'][str(n)]}" for n in want
                         if n in starts and starts[n] != s["questions"][str(n)]]
        if problems: bad += 1; print(s["exam_id"], "; ".join(problems))
        s["parts"] = {str(n): parts[n] for n in sorted(parts) if n in want}
    text = json.dumps(data, ensure_ascii=False, indent=1) + "\n"
    file.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(done)} files, {sum(len(s['parts']) for s in data['solutions'])} answers, {bad} files with problems")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
