"""Copy tags to identical twins and check that every question is tagged.  Usage: python tools/tags/fill.py [--check]"""
import json, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
load = lambda p: json.loads(p.read_text(encoding="utf-8"))


def main():
    tax = load(ROOT / "data/taxonomy.json")
    topics = {t["id"] for t in tax["topics"]}
    contents = {c["id"] for c in tax["contents"]}
    exams = {p.stem: load(p)["questions"] for p in sorted((ROOT / "data/questions").glob("*.json"))}
    tags = {}
    for p in (ROOT / "data/tags").glob("*.json"):
        for t in load(p)["questions"]:
            tags[t["id"]] = t
    problems = []
    for exam, questions in exams.items():
        out = []
        for q in questions:
            t = tags.get(q["same_as"] or q["id"])
            if t is None:
                problems.append(f"{q['id']}: not tagged")
                continue
            t = {**t, "id": q["id"]}
            if not q["same_as"]:
                if not t["topics"] or set(t["topics"]) - topics:
                    problems.append(f"{q['id']}: topics {t['topics']}")
                if not t["contents"] or set(t["contents"]) - contents:
                    problems.append(f"{q['id']}: contents {sorted(set(t['contents']) - contents) or 'empty'}")
                if not t["summary"].strip() or t["confidence"] not in ("high", "low"):
                    problems.append(f"{q['id']}: summary or confidence")
                if t["confidence"] == "low" and not t.get("note"):
                    problems.append(f"{q['id']}: low confidence without a note")
            out.append(t)
        if out and "--check" not in sys.argv:
            rows = ",\n".join("  " + json.dumps(t, ensure_ascii=False) for t in out)
            text = f'{{ "schema": 1, "exam_id": "{exam}", "questions": [\n{rows}\n] }}\n'
            (ROOT / "data/tags" / f"{exam}.json").write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(exams)} exams, {len(problems)} problems")
    print("\n".join(problems[:40]))
    return bool(problems)


if __name__ == "__main__":
    sys.exit(main())
