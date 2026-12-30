"""How hard each question is beside the others of its paper, 1 (easy) to 5 (hard), written to `difficulty` in data/tags.

`rated.json` holds questions that were read and rated by hand. A ridge regression over what is known of a question (its
tags, parts, length, place in the exam) carries that to the rest, and every paper is then shared out over the five levels.
Usage: python tools/difficulty/fit.py [--write]     (needs the exam PDFs in data/pdf)"""
import json, re, sys
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
SHARES = [0.12, 0.24, 0.30, 0.22, 0.12]
load = lambda p: json.loads(Path(p).read_text(encoding="utf-8"))


def read(path):
    import pypdfium2 as pdfium
    d, out = load(path), {}
    pdf = pdfium.PdfDocument(ROOT / f"data/pdf/{d['exam_id']}.pdf")
    for q in d["questions"]:
        if q["same_as"]: continue
        text, height = "", 0
        for s in q["segments"]:
            x0, y0, x1, y1 = s["rect"]
            page = pdf[s["page"]]
            text += page.get_textpage().get_text_bounded(x0, page.get_height() - y1, x1, page.get_height() - y0) + "\n"
            height += y1 - y0
        out[q["id"]] = {"text": text, "height": height, "number": q["number"], "small": bool(q.get("small"))}
    return out


def main():
    with ProcessPoolExecutor(6) as ex:
        asked = {k: v for o in ex.map(read, sorted((ROOT / "data/questions").glob("*.json")), chunksize=8) for k, v in o.items()}
    exams = {e["id"]: e for e in load(ROOT / "data/manifest.json")["exams"]}
    tags = {t["id"]: t for p in (ROOT / "data/tags").glob("*.json") for t in load(p)["questions"]}
    rated = load(Path(__file__).with_name("rated.json"))
    paper = lambda i: (exams[i.rsplit("-q", 1)[0]]["units"], exams[i.rsplit("-q", 1)[0]]["paper"])
    ids = list(asked)

    def marks(i):
        words = {"w:" + w for w in re.findall(r"[א-ת]{3,}", tags[i]["summary"])}
        main = tags[i]["topics"][0]
        return {"t:" + main, f"t:{main}/{paper(i)[0]}", *("c:" + c for c in tags[i]["contents"]), *words}
    count = Counter(x for i in ids for x in marks(i))
    slugs = sorted(k for k, n in count.items() if n >= 25)

    def row(i):
        q, t = asked[i], tags[i]
        text = q["text"]
        parts = len(re.findall(r"(?m)^\s*[א-ח]\s*\.", text))
        have = marks(i)
        return [parts / 2, len(text) / 400, q["height"] / 200, len(t["contents"]) / 2, len(t["topics"]),
                2 * len(re.findall("הוכ[חי]", text)) ** 0.5, 1.5 * bool(re.search("פרמטר|הבע|הביעו", text)), bool(re.search("נמק", text)),
                2 * q["small"], *(1.0 * (s in have) for s in slugs), *(1.5 * (paper(i) == p) for p in papers)]

    papers = sorted({paper(i) for i in ids})
    X = np.array([row(i) for i in ids]); mean = X.mean(0); X = X - mean
    at = {i: n for n, i in enumerate(ids)}
    known = [i for i in rated if i in at]
    K, y = X[[at[i] for i in known]], np.array([rated[i] for i in known])

    def fit(K, y, a):
        m = y.mean()
        return m, np.linalg.solve(K.T @ K + a * np.eye(K.shape[1]), K.T @ (y - m))
    order = np.random.default_rng(1).permutation(len(y))
    best = None
    for a in (4, 8, 16, 32, 64):
        guess = np.zeros(len(y))
        for f in range(10):
            out = order[f::10]; keep = np.setdiff1d(order, out)
            m, w = fit(K[keep], y[keep], a); guess[out] = m + K[out] @ w
        r = np.corrcoef(guess, y)[0, 1]; off = np.abs(guess - y)
        inside = np.mean([np.corrcoef(guess[g], y[g])[0, 1] for p in papers if (g := np.array([paper(i) == p for i in known])).any()])
        print(f"within a paper {inside:.2f}", end="  ")
        print(f"ridge {a}: correlation {r:.2f}, mean error {off.mean():.2f}, within 1: {(off <= 1).mean():.0%}")
        if best is None or r > best[0]: best = (r, a)
    m, w = fit(K, y, best[1])
    score = dict(zip(ids, m + X @ w)); score.update({i: rated[i] + 0.01 * score[i] for i in known})
    level = {}
    groups = defaultdict(list)
    for i in ids: groups[paper(i)].append(i)
    for p, g in sorted(groups.items()):
        g.sort(key=score.get)
        ends = np.cumsum(SHARES) * len(g)
        for n, i in enumerate(g): level[i] = min(int(np.searchsorted(ends, n, side="right")) + 1, 5)
    for n in np.argsort(-np.abs(w * X.std(0)))[:14]:
        print(round(float(w[n]), 2), ([ "parts", "length", "height", "contents", "topics", "proof", "parameter", "reason", "small"] + slugs + papers)[n])
    if "--write" in sys.argv:
        for p in sorted((ROOT / "data/tags").glob("*.json")):
            d = load(p)
            for t in d["questions"]:
                if t["id"] in level: t["difficulty"] = level[t["id"]]
            rows = ",\n".join("  " + json.dumps(t, ensure_ascii=False) for t in d["questions"])
            p.write_text(f'{{ "schema": 1, "exam_id": "{d["exam_id"]}", "questions": [\n{rows}\n] }}\n', encoding="utf-8", newline="\n")
    else:
        rng = np.random.default_rng(3)
        for p, g in sorted(groups.items()):
            print(p)
            for l in range(1, 6):
                for i in rng.choice([i for i in g if level[i] == l and i not in rated], 3, replace=False): print("  ", l, tags[i]["summary"])


if __name__ == "__main__":
    main()
