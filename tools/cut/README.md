# Question cutting

Turns `data/pdf/*.pdf` into `data/questions/*.json` (format: `docs/PLAN.md`).

    python tools/cut/cut.py            # all exams, including same_as (about 30 s)
    python tools/cut/cut.py 35572-2024-1   # some exams; then run same.py, since same_as is reset
    python tools/cut/small.py          # after cut.py or answers.py on 35571 exams since 2022: divides question 1
    python tools/cut/same.py           # same_as only, prints every pair with its scores
    python tools/cut/check.py          # automatic check, exit code 1 on problems
    python tools/cut/render.py         # previews in data/cuts (git-ignored)
    python tools/cut/render.py --sheets DIR --height 700   # pages with the cuts drawn on them

On Windows set `PYTHONUTF8=1` if printing Hebrew fails.

## How it works

- `pagelib.py` reads characters (repairing the 8-bit Hebrew fonts of 2004-2010 and glyphs drawn twice) and a rendered ink map.
- `cut.py` finds the question numbers: lone digits with one right edge, running 1..N. It then walks down each page by rows of ink.
  A number starts a question, a heading or instruction ends it, anything else belongs to the open question, also on later pages.
- Headers are cut off. "Continued on page N" and crop marks are masked where they share rows with the text.
- `same.py` compares papers of one sitting by text and rendered image, never by number. The lowest code is the original.
  Close pairs that are not marked get a review note.

## Rules

- **Column**: from the left margin to the right edge of the body text, without the number gutter. One value per exam,
  with the width snapped to the layout: 371 pt (to 2017; about 375 as measured in the oldest files), 458 pt (2018-2022), 487 pt (2023 on).
- **Number**: it stands right of the column, so it is normally outside the rect. It is masked only where a figure widens the rect.
- **Points**: they appear only in headings and instructions, never in a question's title line, so nothing is masked.
  If one ever stands alone in a title line, mask it; otherwise leave it in.
- **Type size**: Hebrew letters are 6.2-6.6 pt high in every era, but the columns differ. Scaled to one column width, letters
  range from 12.75 to 17.69 (x1000 of the column), so the oldest exams come out about 39% larger than the newest.
  Scaling by points instead keeps the type within about 7%. `cut.py --sizes` prints the table.

## Fixing a cut by hand

Add to `overrides.json` and rerun `cut.py`. Every key is optional; what is given replaces the computed value.

    {"35572-2024-1": {"skip_pages": [6], "instructions": "...",
      "questions": {"5": {"segments": [{"page": 4, "column": [..], "rect": [..], "masks": []}],
                          "review": [], "same_as": "35007-2012-1-q1"}}}}

The file now holds 27 `same_as` decisions made by eye: same question, but set with different spacing.
