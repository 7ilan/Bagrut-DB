"""Cut previews (data/cuts/*.png) and overlay sheets for checking by eye."""
import argparse
import json
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import pypdfium2 as pdfium
from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).parent))
from cut import OUT, PDF, ROOT, WORKERS

CUTS = ROOT / "data/cuts"


def segment_image(doc, seg, scale):
    page = doc[seg["page"]]
    img = page.render(scale=scale).to_pil().convert("RGB")
    d = ImageDraw.Draw(img)
    for m in seg["masks"]:
        d.rectangle([v * scale for v in m], fill="white")
    return img.crop([round(v * scale) for v in seg["rect"]])


def question_image(doc, q, scale=None):
    parts = []
    for s in q["segments"]:
        k = scale or 1000 / (s["column"][1] - s["column"][0])
        parts.append((segment_image(doc, s, k), round((s["rect"][0] - s["column"][0]) * k)))
    left = min(o for _, o in parts)
    out = Image.new("RGB", (max(i.width + o - left for i, o in parts), sum(i.height for i, _ in parts)), "white")
    y = 0
    for i, o in parts:
        out.paste(i, (o - left, y)); y += i.height
    return out


def cuts(exam_id):
    data = json.loads((OUT / f"{exam_id}.json").read_text("utf8"))
    doc = pdfium.PdfDocument(PDF / f"{exam_id}.pdf")
    for q in data["questions"]:
        question_image(doc, q).save(CUTS / f"{q['id']}.png")


def overlay(job):
    """All question pages of one exam in a row: rect green, mask red, column blue."""
    exam_id, height = job
    data = json.loads((OUT / f"{exam_id}.json").read_text("utf8"))
    doc = pdfium.PdfDocument(PDF / f"{exam_id}.pdf")
    n = max(s["page"] for q in data["questions"] for s in q["segments"])
    ims = []
    for i in range(1, n + 1):
        k = height / doc[i].get_height()
        im = doc[i].render(scale=k).to_pil().convert("RGB")
        d = ImageDraw.Draw(im, "RGBA")
        for q in data["questions"]:
            for s in q["segments"]:
                if s["page"] != i: continue
                r = [v * k for v in s["rect"]]
                d.rectangle(r, outline=(0, 140, 0, 255), fill=(0, 200, 0, 22), width=1)
                for x in s["column"]:
                    d.line([x * k, r[1], x * k, r[3]], fill=(0, 0, 255, 255))
                for m in s["masks"]:
                    d.rectangle([v * k for v in m], fill=(255, 0, 0, 110))
                d.text((2, r[1] + 2), f"{q['number']}{'!' if q['review'] else ''}{'=' if q['same_as'] else ''}", fill=(200, 0, 0, 255))
        ims.append(im)
    row = Image.new("RGB", (sum(i.width + 6 for i in ims), height + 14), (225, 225, 240))
    ImageDraw.Draw(row).text((4, 1), exam_id, fill="black")
    x = 0
    for im in ims:
        row.paste(im, (x, 14)); x += im.width + 6
    return exam_id, row


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("exams", nargs="*")
    ap.add_argument("--sheets", metavar="DIR", help="write overlay sheets here instead of cut previews")
    ap.add_argument("--height", type=int, default=800)
    ap.add_argument("--rows", type=int, default=2)
    a = ap.parse_args()
    ids = a.exams or sorted(f.stem for f in OUT.glob("*.json"))
    CUTS.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(WORKERS) as ex:
        if not a.sheets:
            list(ex.map(cuts, ids)); return
        out = Path(a.sheets); out.mkdir(parents=True, exist_ok=True)
        rows = [r for _, r in ex.map(overlay, [(i, a.height) for i in ids])]
    for k in range(0, len(rows), a.rows):
        g = rows[k:k + a.rows]
        c = Image.new("RGB", (max(r.width for r in g), sum(r.height for r in g)), (225, 225, 240))
        y = 0
        for r in g:
            c.paste(r, (0, y)); y += r.height
        c.save(out / f"sheet{k // a.rows:03d}.png")


if __name__ == "__main__":
    main()
