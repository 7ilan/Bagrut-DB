"""Puts small questions in the place of the questions that consist of them (question 1 of paper 35571 since 2022).

    python tools/cut/small.py

Run it after cut.py or answers.py made the files of those exams anew. The cutting itself is in crates/bagr-cut/src/small.rs,
which also does it for new exams on the user's computer. Exams that are divided already stay as they are.
"""
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data"

# A figure reaches down beside the next small question here: the two share rows, so each hides the other's side.
# exam: (segment without rect and masks, [(rect, masks, letter)])
BY_HAND = {
    "35571-2022-1": (3, [
        ([39.5, 221.5, 504.5, 357.0], [[190.0, 312.0, 504.5, 357.0]], [493.0, 226.75, 501.5, 233.25]),
        ([39.5, 312.0, 504.5, 405.5], [[39.5, 312.0, 190.0, 357.0]], [494.25, 316.5, 501.5, 323.25]),
        ([39.5, 414.5, 504.5, 491.0], [], [495.25, 419.75, 501.25, 426.25]),
        ([39.5, 507.0, 504.5, 663.25], [], [494.0, 511.75, 501.5, 518.25]),
    ]),
}

# Lower edge of a last segment: below it stands only that the next small question is on the next page.
TRIM = {"35571-2022-2-q1-3": 556.5}


def write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n", "utf8", newline="\n")


def by_hand(file, choose, parts):
    first, *rest = file["questions"]
    segment = first["segments"][0]
    small = [{**first, "id": f"{first['id']}-{n}",
              "segments": [{**segment, "rect": rect, "masks": masks, "letter": letter}],
              "small": {"n": n, "of": len(parts), "choose": choose}}
             for n, (rect, masks, letter) in enumerate(parts, 1)]
    return {**file, "questions": small + rest}


def main():
    ids = [p.stem for p in sorted((DATA / "questions").glob("35571-*.json"))]
    todo = [i for i in ids if not any(q.get("small") for q in json.loads((DATA / f"questions/{i}.json").read_text("utf8"))["questions"])]
    run = ["cargo", "run", "-q", "--release", "-p", "bagr-cut", "--example", "small", "--", *ids]
    found = {x["questions"]["exam_id"]: x for x in json.loads(subprocess.run(run, cwd=ROOT, check=True, capture_output=True).stdout)}
    for eid in todo:
        file = found[eid]["questions"]
        if eid in BY_HAND:
            file = by_hand(file, *BY_HAND[eid])
        for q in file["questions"]:
            if q["id"] in TRIM:
                q["segments"][-1]["rect"][3] = TRIM[q["id"]]
        n = sum(1 for q in file["questions"] if q.get("small"))
        print(eid, f"{n} small questions" if n else "left whole")
        if n:
            write(DATA / f"questions/{eid}.json", file)
    path = DATA / "solutions.json"
    data = json.loads(path.read_text("utf8"))
    for s in data["solutions"]:
        if (found.get(s["exam_id"]) or {}).get("small"):
            s["small"] = found[s["exam_id"]]["small"]
    write(path, data)


if __name__ == "__main__":
    main()
