"""Writes crates/bagr-app/ui/components/icon-paths.slint from the SVG files, which stay the source of every icon.

    python design/icons/paths.py            writes it
    python design/icons/paths.py --check    exit code 1 if it is out of date

Icons are drawn as lines and not as coloured pictures: of a picture the renderer keeps a texture for every place and
every colour, and making those took most of the time when the theme changed.
"""
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "crates/bagr-app/ui"
FILES = [*sorted((ROOT / "design/icons").glob("*.svg")), *sorted((UI / "screens").glob("my-test-*.svg"))]


def number(v):
    return f"{float(v):.4f}".rstrip("0").rstrip(".") or "0"


def spaced(d):
    """`a2 2 0 0 1-2-2` with a space between all numbers; the two flags of an arc may stand without one."""
    out, command, n = [], "", 0
    i = 0
    while i < len(d):
        if d[i] in " ,\n":
            i += 1
        elif d[i].isalpha():
            out.append(d[i])
            command, n = d[i].lower(), 0
            i += 1
        elif command == "a" and n % 7 in (3, 4):
            out.append(d[i])
            i, n = i + 1, n + 1
        else:
            m = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)").match(d, i)
            out.append(number(m[0]))
            i, n = m.end(), n + 1
    if out[0] == "m":  # Of its own path the start, but after another one it would count from there.
        out[0] = "M"
        out.insert(3, "l")
    return " ".join(out)


def circle(x, y, r):
    x, y, r = float(x), float(y), float(r)
    return f"M {number(x - r)} {number(y)} a {number(r)} {number(r)} 0 1 0 {number(2 * r)} 0 a {number(r)} {number(r)} 0 1 0 {number(-2 * r)} 0 Z"


def shapes(file):
    """The lines, and the dots, which are filled."""
    lines, dots = [], []
    for e in ET.parse(file).getroot():
        a, kind = e.attrib, e.tag.split("}")[1]
        if kind == "circle":
            lines.append(circle(a["cx"], a["cy"], a["r"]))
        elif kind == "rect":
            x, y, w, h, r = (float(a[k]) for k in ("x", "y", "width", "height", "rx"))
            r, w, h = number(r), number(w - 2 * r), number(h - 2 * r)
            lines.append(f"M {number(x + float(r))} {number(y)} h {w} a {r} {r} 0 0 1 {r} {r} v {h} a {r} {r} 0 0 1 -{r} {r}"
                         f" h -{w} a {r} {r} 0 0 1 -{r} -{r} v -{h} a {r} {r} 0 0 1 {r} -{r} Z")
        elif kind == "path" and "stroke-width" in a:
            for x, y in re.findall(r"M([\d.]+) ([\d.]+)h\.01", a["d"]):
                dots.append(circle(x, y, float(a["stroke-width"]) / 2))
        elif kind == "path":
            lines.append(spaced(a["d"]))
        else:
            raise SystemExit(f"{file.name}: <{kind}> is not known here")
    return " ".join(lines), " ".join(dots)


def write():
    pictures, lines, dots = [], [], []
    for file in FILES:
        name = file.stem
        path = "../../../../design/icons/" if file.parent.name == "icons" else "../screens/"
        pictures.append(f'    property <image> {name}: @image-url("{path}{file.name}");')
        line, dot = shapes(file)
        lines.append(f'        if (icon == {name}) {{ return "{line}"; }}')
        if dot:
            dots.append(f'        if (icon == {name}) {{ return "{dot}"; }}')
    return "\n".join([
        "// Written by design/icons/paths.py from the SVG files. Do not edit.",
        "",
        "// The lines of an icon, for the 20 x 20 grid, and its dots. Empty for a picture that is not one of the icons.",
        "export global IconPaths {",
        *pictures,
        "    public pure function lines(icon: image) -> string {",
        *lines,
        '        return "";',
        "    }",
        "    public pure function dots(icon: image) -> string {",
        *dots,
        '        return "";',
        "    }",
        "}",
        "",
    ])


if __name__ == "__main__":
    target, text = UI / "components/icon-paths.slint", write()
    if "--check" in sys.argv:
        if not target.exists() or target.read_text(encoding="utf-8") != text:
            raise SystemExit(f"{target.name} is out of date: run python design/icons/paths.py")
    else:
        target.write_text(text, encoding="utf-8", newline="\n")
        print(f"{len(FILES)} icons")
