"""Checks the colours of crates/bagr-app/ui/theme.slint: contrast (WCAG) and colour blindness.

    python design/colours/check.py            all pairs, exit code 1 if one is too weak
    python design/colours/check.py --table    the contrast table of docs/design.md

Only the standard library. Colour blindness: Machado, Oliveira and Fernandes 2009, severity 1; distances in OKLab x 100.
"""
import re
import sys
from pathlib import Path

THEME = Path(__file__).resolve().parents[2] / "crates/bagr-app/ui/theme.slint"
LEVELS = ("u5", "u4", "u3")

# text on ground, 4.5
TEXT = [
    *[(t, g) for t in ("ink", "ink2") for g in ("surface", "side", "bg", "hover", "well", "soft", "raised", "cellmark", "pensoft", "main")],
    *[("ink3", g) for g in ("surface", "side", "bg", "hover", "main")],
    *[("accentink", g) for g in ("surface", "main", "side", "hover", "soft", "bg")],
    ("on", "accent"), ("onsand", "sand"), ("on", "accent2"), ("onmark", "mark"),
    ("pen", "surface"), ("pen", "side"), ("pen", "pensoft"),
    ("danger", "surface"), ("danger", "side"), ("ondanger", "danger"),
    ("tink", "tbg"), ("tact", "tbg"),
    *[(u, g) for u in LEVELS for g in ("surface", "main", "hover", "side", "bg", u + "soft")],
    *[(t, u + "soft") for u in LEVELS for t in ("ink", "ink2")],
    ("ink", "cell"), ("ink2", "cell"),
    ("paperaccent", "paper"),
]
# edge of a control on what is around it, 3
EDGES = [
    *[("ctl", g) for g in ("surface", "side", "hover", "main")],
    *[("accent", g) for g in ("surface", "side", "bg", "desk")],
    *[(e, g) for e in ("cellline", "cellmarkline", *[u + "line" for u in LEVELS]) for g in ("surface", "hover", "main")],
    *[("pen", g) for g in ("bg", "desk", "well")],
]
# Pairs that must not be taken for each other, with the least distance: for full colour vision, and colour blind.
APART = [
    *[(a, b, 13, 7) for a, b in (("u5", "u4"), ("u4", "u3"), ("u5", "u3"))],
    *[(a + "line", b + "line", 10, 5) for a, b in (("u5", "u4"), ("u4", "u3"), ("u5", "u3"))],
    *[(u + "soft", "mark", 14, 8) for u in LEVELS],
    *[(u, "pen", 9, 5) for u in LEVELS],
    # Red is only on the close button and in messages, never beside a level: colour blind people have the words.
    *[(u, "danger", 8, 0) for u in LEVELS],
    *[("accentink", u, 10, 5) for u in LEVELS],
    ("accentink", "pen", 12, 6), ("accentink", "danger", 15, 8), ("pen", "danger", 12, 8),
    ("cellmark", "surface", 6, 5),
]
BLIND = {
    "protan": ((0.152286, 1.052583, -0.204868), (0.114503, 0.786281, 0.099216), (-0.003882, -0.048116, 1.051998)),
    "deutan": ((0.367322, 0.860646, -0.227968), (0.280085, 0.672501, 0.047413), (-0.011820, 0.042940, 0.968881)),
    "tritan": ((1.255528, -0.076749, -0.178779), (-0.078411, 0.930809, 0.147602), (0.004733, 0.691367, 0.303900)),
}


def read():
    light, dark = {}, {}
    text = THEME.read_text(encoding="utf-8")
    two = re.compile(r"property <color> (\w+):\s*(?:root\.)?dark \? #(\w{6}) : #(\w{6});")
    mix = re.compile(r"property <color> (\w+): #(\w{6})\.mix\(#(\w{6}), t\)")
    for name, d, l in [*two.findall(text), *mix.findall(text)]:
        light[name], dark[name] = l, d
    for name, both in re.findall(r"property <color> (\w+): #(\w{6});", text):
        light[name] = dark[name] = both
    return {"light": light, "dark": dark}


def linear(h):
    v = [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]
    return [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in v]


def contrast(a, b):
    la, lb = (0.2126 * r + 0.7152 * g + 0.0722 * b for r, g, b in (linear(a), linear(b)))
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


def oklab(rgb):
    r, g, b = rgb
    l, m, s = (max(0.0, v) ** (1 / 3) for v in (
        0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b,
        0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b,
        0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b))
    return (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s)


def distance(a, b, matrix=None):
    pair = []
    for h in (a, b):
        v = linear(h)
        if matrix:
            v = [min(1, max(0, sum(m * c for m, c in zip(row, v)))) for row in matrix]
        pair.append(oklab(v))
    return 100 * sum((x - y) ** 2 for x, y in zip(*pair)) ** 0.5


def check(themes, say=print):
    weak = 0
    for theme, c in themes.items():
        for least, pairs in ((4.5, TEXT), (3.0, EDGES)):
            for a, b in pairs:
                if a in c and b in c and contrast(c[a], c[b]) < least:
                    weak += 1
                    say(f"{theme}: {a} on {b} is {contrast(c[a], c[b]):.2f}, needs {least}")
        for a, b, seen, blind in APART:
            if a not in c or b not in c:
                continue
            found = {"full colour": distance(c[a], c[b]), **{k: distance(c[a], c[b], m) for k, m in BLIND.items()}}
            for kind, d in found.items():
                # Tritan is very rare, about 1 in 10,000.
                if d < {"full colour": seen, "tritan": blind / 2}.get(kind, blind):
                    weak += 1
                    say(f"{theme}: {a} and {b} look alike, {kind}: {d:.1f}")
    return weak


if __name__ == "__main__":
    themes = read()
    if "--table" in sys.argv:
        for a, b in TEXT + EDGES:
            if a in themes["light"] and b in themes["light"]:
                print(f"| `{a}` on `{b}` | " + " | ".join(f"{contrast(c[a], c[b]):.1f}" for c in themes.values()) + " |")
    weak = check(themes)
    print(f"{len(themes['light'])} colours, " + (f"{weak} too weak" if weak else "all pairs pass"))
    sys.exit(weak > 0)
