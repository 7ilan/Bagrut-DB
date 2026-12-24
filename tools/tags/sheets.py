"""Contact sheets of the questions that have no tags yet, for tagging by eye.
Usage: python tools/tags/sheets.py OUT_DIR [--batch 110]   -> OUT_DIR/bNN/sNN.png and OUT_DIR/bNN/ids.txt"""
import argparse, json, sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import pypdfium2 as pdfium
from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "cut"))
from cut import OUT, PDF, ROOT, WORKERS
from render import question_image

W, H, HEAD = 760, 1560, 24


def batch(job):
    folder, ids = job
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "ids.txt").write_text("\n".join(ids) + "\n", "utf-8", newline="\n")
    font = ImageFont.truetype("arialbd.ttf", 18)
    docs, sheets, x, y = {}, [], 1, H
    for qid in ids:
        exam = qid.rsplit("-q", 1)[0]
        if exam not in docs:
            docs[exam] = (pdfium.PdfDocument(PDF / f"{exam}.pdf"), {q["id"]: q for q in json.loads((OUT / f"{exam}.json").read_text("utf8"))["questions"]})
        im = question_image(docs[exam][0], docs[exam][1][qid])
        im = im.resize((W - 10, round(im.height * (W - 10) / im.width)), Image.LANCZOS)
        if im.height > H - HEAD: im = im.resize((round(im.width * (H - HEAD) / im.height), H - HEAD), Image.LANCZOS)
        if y + HEAD + im.height > H:
            x, y = x + 1, 0
            if x > 1: x = 0; sheets.append(Image.new("RGB", (2 * W, H), "white"))
        d = ImageDraw.Draw(sheets[-1])
        d.rectangle([x * W, y, x * W + W - 4, y + HEAD - 3], fill="#1d4ed8")
        d.text((x * W + 6, y + 1), qid, fill="white", font=font)
        sheets[-1].paste(im, (x * W + 4, y + HEAD)); y += HEAD + im.height + 6
    for i, s in enumerate(sheets): s.save(folder / f"s{i+1:02}.png")
    return folder.name, len(ids), len(sheets), ids[0], ids[-1]


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("out", type=Path); ap.add_argument("--batch", type=int, default=110)
    a = ap.parse_args()
    done = {t["id"] for p in (ROOT / "data/tags").glob("*.json") for t in json.loads(p.read_text("utf8"))["questions"]}
    by_code = {}
    for p in sorted(OUT.glob("*.json")):
        for q in json.loads(p.read_text("utf8"))["questions"]:
            if not q["same_as"] and q["id"] not in done: by_code.setdefault(p.stem[:5], []).append(q["id"])
    jobs = []
    for ids in by_code.values():
        n = max(1, round(len(ids) / a.batch))
        for i in range(n): jobs.append((a.out / f"b{len(jobs)+1:02}", ids[len(ids) * i // n:len(ids) * (i + 1) // n]))
    with ProcessPoolExecutor(WORKERS) as ex:
        for r in ex.map(batch, jobs): print(*r)


if __name__ == "__main__":
    main()
