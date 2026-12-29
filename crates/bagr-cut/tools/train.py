"""Learns the weights of src/model.bin from the tagged questions in data/tags.

    compare features all > features.json          # the example of this crate, needs the exam PDFs
    python train.py features.json                 # all exams: the file to ship
    python train.py features.json --until 2024    # to measure on later exams with `compare tags 2025 2026`

Format, little endian: u16 count, then words as u8 length + letters (Hebrew as 0xE0 + letter, else ASCII).
Then three lists of labels (main topic, further topics, contents): u16 count, each label its word, f32 bias, f32 unit,
u16 count, and pairs of u16 word number and i8 weight. A score is bias + unit * sum of weights; yes if above 0.
"""
import json
import struct
import sys
import warnings
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

warnings.filterwarnings("ignore")
from scipy.sparse import csr_matrix  # noqa: E402
from sklearn.linear_model import LogisticRegression  # noqa: E402

ROOT = Path(__file__).resolve().parents[3]
SEEN_IN = 6             # questions a word must be in
MIN_LABEL = 15          # questions a tag must be on
GOOD_TOPIC, GOOD_CONTENT = 0.70, 0.70   # precision a tag must reach on exams it did not learn from
C_MAIN, C_YES = 1.0, 0.7


def fit(X, y, c):
    m = LogisticRegression(penalty="l1", solver="liblinear", C=c, max_iter=300).fit(X, y)
    return m.coef_[0], m.intercept_[0]


def folds(groups):
    """Whole sittings together: the papers of one sitting share questions."""
    names = sorted(set(groups))
    return [np.array([names.index(g) % 4 == k for g in groups]) for k in range(4)]


def outside(X, y, groups, c):
    """Scores of every question from weights that did not see its sitting."""
    out = np.full(len(y), -9.0)
    for test in folds(groups):
        if y[~test].sum() < 3: continue
        w, b = fit(X[~test], y[~test], c)
        out[test] = X[test] @ w + b
    return out


def yes(args):
    """A label with its threshold moved into the bias, or None if it is guessed badly."""
    name, X, y, groups, good = args
    if y.sum() < MIN_LABEL: return name, None, "too few"
    s = outside(X, y, groups, C_YES)
    order = np.argsort(-s)
    hits = np.cumsum(y[order])
    given = np.arange(1, len(y) + 1)
    precision, recall = hits / given, hits / y.sum()
    f = 2 * precision * recall / (precision + recall + 1e-9)
    f[(precision < good) | (given < 6)] = 0
    k = int(f.argmax())
    if f[k] < .25: return name, None, f"badly guessed, F {f[k]:.2f}"
    w, b = fit(X, y, C_YES)
    return name, (w, b - s[order[k]]), f"precision {precision[k]:.2f} recall {recall[k]:.2f}"


def main_topic(args):
    name, X, y = args
    return name, fit(X, y, C_MAIN) if y.sum() >= 3 else None, ""


def letters(w):
    return bytes(0xE0 + ord(c) - 0x5D0 if "\u05d0" <= c <= "\u05ea" else ord(c) for c in w)


def main():
    until = int(sys.argv[sys.argv.index("--until") + 1]) if "--until" in sys.argv else 9999
    X, main_y, topics, contents, groups = [], [], [], [], []
    for e in json.loads(Path(sys.argv[1]).read_text("utf8")):
        code, year, month = e["id"].split("-")
        if int(year) > until: continue
        tags = json.loads((ROOT / "data/tags" / f"{e['id']}.json").read_text("utf8"))["questions"]
        for f, t in zip(e["features"], tags):
            if sum(any("\u05d0" <= c <= "\u05ea" for c in w) and w[0] not in "#@" for w in f) < 8: continue   # letters unreadable
            X.append(f); main_y.append(t["topics"][0]); topics.append(t["topics"]); contents.append(t["contents"])
            groups.append(f"{year}-{month}")
    n = Counter(w for f in X for w in f)
    vocab = {w: i for i, w in enumerate(sorted(w for w, k in n.items() if k >= SEEN_IN))}
    rows = [(i, vocab[w]) for i, f in enumerate(X) for w in f if w in vocab]
    M = csr_matrix((np.ones(len(rows)), np.array(rows).T), shape=(len(X), len(vocab)))
    print(f"{len(X)} questions, {len(vocab)} words")
    has = lambda lists, name: np.array([name in l for l in lists]).astype(int)
    with ProcessPoolExecutor(4) as pool:
        mains = list(pool.map(main_topic, [(t, M, has([[m] for m in main_y], t)) for t in sorted(set(main_y))]))
        also = list(pool.map(yes, [(t, M, has(topics, t), groups, GOOD_TOPIC) for t in sorted(set(sum(topics, [])))]))
        cont = list(pool.map(yes, [(t, M, has(contents, t), groups, GOOD_CONTENT) for t in sorted(set(sum(contents, [])))]))
    lists = [[(name, *m) for name, m, _ in l if m] for l in (mains, also, cont)]
    for name, m, why in also + cont: print(f"  {'' if m else 'LEFT OUT '}{name}: {why}")

    # Only the words that some weight uses.
    def small(w):
        unit = max(abs(w).max(), 1e-6) / 127
        q = np.round(w / unit).astype(int)
        return unit, {i: int(q[i]) for i in np.flatnonzero(abs(q) >= 2)}
    lists = [[(name, b, *small(w)) for name, w, b in l] for l in lists]
    used = sorted({i for l in lists for *_, q in l for i in q})
    number = {i: k for k, i in enumerate(used)}
    names = list(vocab)
    out = struct.pack("<H", len(used))
    for i in used: w = letters(names[i])[:255]; out += bytes([len(w)]) + w
    for l in lists:
        out += struct.pack("<H", len(l))
        for name, b, unit, q in l:
            out += bytes([len(name)]) + name.encode() + struct.pack("<ffH", b, unit, len(q))
            for i, v in q.items(): out += struct.pack("<Hb", number[i], v)
    target = Path(__file__).resolve().parents[1] / "src/model.bin"
    target.write_bytes(out)
    print(f"{len(out)} bytes, {len(used)} words, {[len(l) for l in lists]} labels")


if __name__ == "__main__":
    main()
