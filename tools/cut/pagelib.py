"""Reading a page: positioned characters, text lines and rendered ink. Knows nothing about questions."""
import ctypes
import re
import unicodedata
from dataclasses import dataclass, field

import numpy as np
import pypdfium2 as pdfium
import pypdfium2.raw as raw

SCALE = 4.0          # pixels per point for the ink map
INK_LEVEL = 200      # grey below this counts as ink
HEB = re.compile("[\u05d0-\u05ea]")

# Hebrew in the 2004-2010 files: an 8-bit font read as Mac Roman (a few codes as Latin-1).
# Letters sit at 0xE0-0xFA as in cp1255; punctuation and digits are ASCII + 0x80.
LATIN1 = {0xF0: 0xF0, 0xB0: 0xB0, 0xB2: 0xB2, 0xB3: 0xB3, 0xB9: 0xB9, 0xBA: 0xBA, 0xAD: 0xAD}


@dataclass
class Char:
    text: str
    x0: float
    y0: float
    x1: float
    y1: float
    base: float      # baseline, y down
    font: str
    size: float = 0.0


@dataclass
class Line:
    base: float
    chars: list = field(default_factory=list)

    @property
    def x0(self): return min(c.x0 for c in self.chars)
    @property
    def x1(self): return max(c.x1 for c in self.chars)
    @property
    def y0(self): return min(c.y0 for c in self.chars)
    @property
    def y1(self): return max(c.y1 for c in self.chars)
    @property
    def text(self): return logical_text(self.chars)
    @property
    def squeezed(self): return re.sub(r"\s", "", self.text)


def logical_text(chars):
    """Text in reading order from glyphs on one line. Good for headings; formulas stay approximate."""
    cs = sorted(chars, key=lambda c: -(c.x0 + c.x1))
    out, ltr, prev = [], [], None
    def flush():
        out.extend(reversed(ltr)); ltr.clear()
    for c in cs:
        gap = prev is not None and prev.x0 - c.x1 > 0.16 * max(6.0, c.size)
        if re.match(r"[0-9A-Za-z]", c.text) or (ltr and c.text in ".," and not gap):
            if gap:
                if ltr: ltr.append(" ")
                else: out.append(" ")
            ltr.append(c.text)
        else:
            flush()
            if gap: out.append(" ")
            out.append({"(": ")", ")": "("}.get(c.text, c.text))   # visual order: brackets mirror
        prev = c
    flush()
    return re.sub(r"\s+", " ", "".join(out)).strip()


class Page:
    def __init__(self, doc, index):
        self.index = index
        self.pdf = doc[index]
        self.w, self.h = self.pdf.get_size()
        img = self.pdf.render(scale=SCALE, grayscale=True).to_numpy()
        self.gray = img[:, :, 0] if img.ndim == 3 else img
        self.ink = self.gray < INK_LEVEL
        raw = [c for c in self._chars() if self._visible(c)]
        self.erased = self._booklet(raw)
        self.chars = [c for c in raw if not any(b[0] <= (c.x0 + c.x1) / 2 <= b[2] and b[1] <= (c.y0 + c.y1) / 2 <= b[3] for b in self.erased)]
        self.lines = self._lines()
        self.has_text = len(self.chars) > 20

    def _booklet(self, chars):
        """The 3-unit exams are answer booklets: patterned strips at the edge and squared paper to write on.
        Takes both out of the ink map and returns their boxes."""
        boxes, k = [], SCALE
        share = self.ink.mean(axis=0)
        n = len(share)
        for side in (1, -1):
            v = share[::side]
            dense = v[:int(90 * k)] > .22
            if dense.mean() < .3: continue
            on = np.where(dense)[0]
            gap = np.where(np.diff(on) > 4 * k)[0]
            end = int(on[gap[0]] if len(gap) else on[-1])           # the pattern, then two long lines beside it
            far = [i for i in range(end, min(n, end + int(14 * k))) if v[i] > .9]
            end = (far[-1] if far else end) + int(1.5 * k)
            boxes.append([0, 0, end / k, self.h] if side == 1 else [(n - end) / k, 0, self.w, self.h])
        for b in boxes: self.ink[:, int(b[0] * k):int(np.ceil(b[2] * k))] = False
        chars = [c for c in chars if not any(b[0] <= (c.x0 + c.x1) / 2 <= b[2] for b in boxes)]
        # Squared paper: long horizontal lines at an even distance, crossed by many upright ones.
        lines = []
        for y in np.where(self.ink.sum(axis=1) > 150 * k)[0]:
            xs = np.where(self.ink[y])[0]
            cut = np.where(np.diff(xs) > 18 * k)[0]
            a, b = max(zip(np.r_[0, cut + 1], np.r_[cut, len(xs) - 1]), key=lambda t: xs[t[1]] - xs[t[0]])
            if xs[b] - xs[a] < 330 * k: continue
            if lines and y - lines[-1][1] <= 3: lines[-1][1] = y; lines[-1][2] = min(lines[-1][2], xs[a]); lines[-1][3] = max(lines[-1][3], xs[b])
            else: lines.append([y, y, xs[a], xs[b]])
        run = []
        def close():
            if len(run) < 3: return
            y0, y1, x0, x1 = run[0][0], run[-1][1], min(l[2] for l in run), max(l[3] for l in run)
            upright = (self.ink[y0:y1, x0:x1 + 1].mean(axis=0) > .3).astype(np.int8)
            if (np.diff(upright) == 1).sum() < 18: return
            # Words below it other than the foot of the page: it is the graph of a question, not paper to write on.
            low = {}
            for c in chars:
                if c.y0 > y1 / k + 2 and c.y1 < .9 * self.h and HEB.search(c.text): low.setdefault(round(c.base), []).append(c)
            if any(len(t) > 12 and not re.search("המשך|יוצרים|להעתיק|מחברת|טיוטה|הצלחה", "".join(c.text for c in sorted(t, key=lambda c: -c.x0)))
                   for t in low.values()): return
            # The rows at its ends may be of another height; and nothing below it belongs to a question.
            for l in lines[::-1]:
                if 0 < y0 - l[0] < 24 * k and abs(l[2] - x0) < 4 * k and abs(l[3] - x1) < 4 * k: y0 = l[0]
            step = int(np.median([b[0] - a[0] for a, b in zip(run, run[1:])]))
            if y0 > step and self.ink[y0 - step:y0 - 3, x0:x1 + 1][:, upright > 0].mean() > .4: y0 -= step + 3
            y1 = max(y1, min([y1 + 40 * k, .95 * self.h * k] + [c.y0 * k - 12 for c in chars if c.y0 * k > y1]))
            boxes.append([x0 / k - 2, y0 / k - 1.5, x1 / k + 2, y1 / k + 1.5])
        for l in lines:
            if run:
                step = l[0] - run[-1][0]
                if not 7 * k < step < 22 * k or len(run) > 1 and abs(step - (run[-1][0] - run[-2][0])) > 1.2 * k:
                    close(); run = [run[-1]] if 7 * k < step < 22 * k else []
            run.append(l)
        close()
        for b in boxes: self.ink[max(0, int(b[1] * k)):int(np.ceil(b[3] * k)) + 8, max(0, int(b[0] * k) - 12):int(np.ceil(b[2] * k)) + 12] = False
        return boxes

    def _chars(self):
        tp = self.pdf.get_textpage()
        rows = []
        buf = ctypes.create_string_buffer(256)
        flags = ctypes.c_int()
        ox, oy = ctypes.c_double(), ctypes.c_double()
        # user space -> displayed top-left space, through pdfium itself (CropBox and rotation included)
        def to_dev(x, y):
            dx, dy = ctypes.c_int(), ctypes.c_int()
            raw.FPDF_PageToDevice(self.pdf, 0, 0, int(self.w * 100), int(self.h * 100), 0, x, y,
                                  ctypes.byref(dx), ctypes.byref(dy))
            return dx.value / 100, dy.value / 100
        for i in range(tp.count_chars()):
            if raw.FPDFText_IsGenerated(tp, i) == 1:
                continue
            u = raw.FPDFText_GetUnicode(tp, i)
            n = raw.FPDFText_GetFontInfo(tp, i, buf, 256, ctypes.byref(flags))
            font = buf.raw[:max(0, n - 1)].decode("utf8", "replace")
            l, b, r, t = tp.get_charbox(i)
            ax, ay = to_dev(l, t); bx, by = to_dev(r, b)
            raw.FPDFText_GetCharOrigin(tp, i, ctypes.byref(ox), ctypes.byref(oy))
            _, base = to_dev(ox.value, oy.value)
            ll, lb, lr, lt = tp.get_charbox(i, loose=True)
            rows.append([u, min(ax, bx), min(ay, by), max(ax, bx), max(ay, by), base, font, abs(lt - lb)])
        legacy = set()
        for r in rows:
            b = _mac(r[0])
            if b is not None and 0xE0 <= b <= 0xFA:
                legacy.add(r[6])
        out, seen = [], set()
        for u, x0, y0, x1, y1, base, font, size in rows:
            ch = chr(u) if u else "\ufffd"
            if font in legacy:
                b = _mac(u)
                if b is not None:
                    if 0xE0 <= b <= 0xFA: ch = bytes([b]).decode("cp1255", "replace")
                    elif 0xA1 <= b <= 0xBF: ch = chr(b - 0x80)
            if ch.isspace() or unicodedata.category(ch) == "Cc" or x1 - x0 < 0.05 or y1 - y0 < 0.05:
                continue
            if x1 < 0 or x0 > self.w or y1 < 0 or y0 > self.h:
                continue
            key = (ch, round(x0, 1), round(y0, 1))       # imitation bold: the same glyph drawn twice
            if key in seen:
                continue
            seen.add(key)
            out.append(Char(ch, x0, y0, x1, y1, base, font, size))
        return out

    def _visible(self, c):
        """Some files hold leftover characters that are never drawn."""
        return self.gray[int(c.y0 * SCALE):int(c.y1 * SCALE) + 2, int(c.x0 * SCALE):int(c.x1 * SCALE) + 2].min(initial=255) < INK_LEVEL

    def _lines(self, tol=1.6):
        lines = []
        for c in sorted(self.chars, key=lambda c: c.base):
            if lines and c.base - lines[-1].base <= tol:
                lines[-1].chars.append(c)
            else:
                lines.append(Line(c.base, [c]))
        return lines

    def bands(self, y0=0.0, y1=None, x0=0.0, x1=None):
        """Runs of rows that hold ink, as (top, bottom) in points."""
        a, b = int(y0 * SCALE), int((y1 if y1 is not None else self.h) * SCALE)
        l, r = int(max(0, x0) * SCALE), int((x1 if x1 is not None else self.w) * SCALE)
        rows = self.ink[a:b, l:r].any(axis=1).astype(np.int8)
        d = np.diff(np.concatenate([[0], rows, [0]]))
        return [((s + a) / SCALE, (e + a) / SCALE) for s, e in zip(np.where(d == 1)[0], np.where(d == -1)[0])]

    def ink_box(self, x0, y0, x1, y1):
        """Tight box of the ink inside a rectangle, or None."""
        a, b, l, r = (int(round(v * SCALE)) for v in (max(0, y0), y1, max(0, x0), x1))
        sub = self.ink[a:b, l:r]
        ys, xs = np.where(sub.any(axis=1))[0], np.where(sub.any(axis=0))[0]
        if not len(ys):
            return None
        return ((xs[0] + l) / SCALE, (ys[0] + a) / SCALE, (xs[-1] + 1 + l) / SCALE, (ys[-1] + 1 + a) / SCALE)


def _mac(u):
    if u in LATIN1:
        return LATIN1[u]
    try:
        return chr(u).encode("mac_roman")[0] if u > 127 else None
    except (UnicodeEncodeError, ValueError):
        return None


def open_pages(path):
    doc = pdfium.PdfDocument(path)
    return doc, [Page(doc, i) for i in range(len(doc))]
