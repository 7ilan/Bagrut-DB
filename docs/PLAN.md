# Plan and contracts, version 1

This file says how it is split and what formats the pieces share.
Change a contract only through the coordinator, and update this file in the same commit.

## Folder layout and ownership

| Path | Owner piece | In git |
|---|---|---|
| `spikes/<toolkit>/`, `docs/gui-spike.md` | 1 GUI spike | report and small sources |
| `tools/fetch.py`, `data/manifest.json` | 2 fetcher | yes |
| `data/pdf/{exam_id}.pdf` | 2 fetcher | NO |
| `tools/fetch_solutions.py`, `data/solutions.json` | 2b solutions | yes |
| `data/solutions/{exam_id}.pdf` | 2b solutions | NO |
| `tools/cut/`, `data/questions/{exam_id}.json` | 3 cutting | yes |
| `data/cuts/{exam_id}-q{n}.png` (review previews) | 3 cutting | NO |
| `data/taxonomy.json` | coordinator | yes |
| `data/changelog.json` | every release | yes |
| `data/tags/{exam_id}.json`, `tools/tags/` | 4 tagging | yes |
| `crates/bagr-core/` model, loading, filtering, sheet model, user state | 5a | yes |
| `crates/bagr-pdf/` page/region rendering, sheet layout, PDF export | 5b | yes |
| `crates/bagr-app/` the window | 5c, 6 | yes |

`exam_id` = `{code}-{year}-{month}`, e.g. `35007-2006-1`. Code has five digits. Month is 1, 6 or 8, or that of a sitting held only in some years: 2 (winter, for those who missed it), 3 (late winter), 9 (special summer).

## Coordinates

All rectangles are `[x0, y0, x1, y1]` in PDF points, origin at the TOP LEFT of the page as displayed
(CropBox and page rotation applied: the space of pypdfium2 `page.get_size()`), y growing down.
Pages count from 0.

## data/manifest.json

```json
{ "schema": 1, "exams": [ {
  "id": "35007-2006-1", "code": "35007", "units": 5, "paper": 2,
  "year": 2006, "month": 1, "season": "winter", "moed": "a",
  "url": "https://...", "bytes": 123456, "sha256": "...", "pages": 8,
  "text_layer": "full"
} ] }
```

- `season`: `winter` | `summer`. `moed`: `a` | `b` (month 8 = summer, moed b) | `special` (months 2, 3 and 9).
- `text_layer`: `full` | `partial` | `none` (some pages / no page has text).
- A PDF whose content is not the sitting its URL says, or not a maths exam, gets `"problem": "..."`.
- A sitting that was probed and not found is listed in a top-level `"missing": ["35807-2018-6", ...]`.

## data/questions/{exam_id}.json

```json
{ "schema": 1, "exam_id": "35007-2006-1",
  "instructions": "ענו על שלוש...",
  "questions": [ {
    "id": "35007-2006-1-q1", "number": 1, "chapter": 1, "chapter_title": "פרק ראשון ...", "points": "33⅓",
    "segments": [ { "page": 1, "column": [70.9, 524.4], "rect": [60.0, 120.5, 535.0, 610.0],
                    "masks": [[508.0, 121.0, 524.4, 136.0]] } ],
    "review": [], "same_as": null
  } ] }
```

- A question is an ordered list of segments, stacked vertically when shown. One segment per page part.
- `column` = left and right edge of the body text column, shared by the whole page (normally the whole exam).
  Consumers scale EVERY segment by `target_width / (x1 - x0)` of its column. Never by the question's own ink.
  This is what keeps type size uniform.
- `rect` = the area to show. It may reach outside the column if a figure does. Its top and bottom are tight to the
  content (about 3 pt of air).
- `masks` = areas inside `rect` not to be drawn: the original question number, a stray footer, a crop mark.
  Exporters exclude them with a clip path, so they must not touch content that should stay.
- Type size: columns are 371 pt (to 2017), 458 (2018-2022) and 487 (2023 on) in the same type, so filling the width makes
  the oldest type up to 39% larger. `Options.scaling` in a sheet chooses between filling the width and one type size.
- `review` = list of short reasons why a person should look at this cut. Empty = confident.
- `same_as` = id of the canonical question when the content is identical to one in another paper of the same
  sitting (canonical = the lowest code), else null.
- `small` = `{"n": 2, "of": 4, "choose": 2}` on a question that is one of the independent small ones which question 1 of paper
  35571 consists of since 2022: the second of 4, of which students answer 2. Its id is `{exam_id}-q1-2` and `number` stays 1;
  there is no entry for question 1 as a whole. Its first segment has `letter`: the box of the printed letter and its full
  stop, which a test covers with the letter of the place that the small question has there.
  In a test all of them share one item, `Item::Small`; `SheetDoc::divide` turns the whole question of an older test into it.

## data/taxonomy.json and data/tags/{exam_id}.json

The taxonomy has `topics` (broad; a question has one primary and maybe more) and `contents` (specific things it
contains). Ids are stable ASCII slugs; `he` is the label.

```json
{ "schema": 1, "exam_id": "35007-2006-1", "questions": [ {
  "id": "35007-2006-1-q1", "topics": ["analytic-geometry"], "contents": ["locus", "ellipse"],
  "summary": "מקום גאומטרי של אמצעי קטעים, המתקבל הוא אליפסה",
  "confidence": "high", "note": "" } ] }
```

- `topics[0]` is the primary topic; it also makes the default question title in a sheet.
- `summary` is one short Hebrew line in OUR words (search text), not copied from the exam.
- `confidence`: `high` | `low`. Low ones are listed as doubtful, with the reason in `note`.
- Tag what the solution needs, including things never named in the text.

## Runtime data

- Metadata (manifest, questions, tags, taxonomy) is embedded in the exe at build time.
- PDFs: first existing of `$BAGRUT_DB_DATA/pdf`, `data/pdf` beside the exe or in any parent folder of it,
  `%LOCALAPPDATA%\Bagrut DB\pdf`. The app can download missing PDFs from the manifest URL into that folder
  and must check the sha256.
- Newer exams and solutions: `%LOCALAPPDATA%\Bagrut DB\supplement\{exam_id}.json`, one file per exam (`bagr-core/src/supplement.rs`:
  the exam's manifest entry, its question, tag and solution entries in the formats above, and when it was added). Merged with the
  embedded data on load and while running; what is embedded wins for the same exam. A file that fails the checks of `validate`
  is deleted and fetched again. `rounds.json` beside them remembers when to look next.
- An exam that could not be cut has `whole_pages`: one entry per page with ids `{exam_id}-p{n}`, never `-q{n}`.
- `bagr-core/src/watch.rs` looks for them: one request to the list of the Ministry's archive page (`/bagmgr/Ajax.ashx`, newest
  first, which also shows new paper codes and solutions), then papers that ought to exist but are not listed. Once a day,
  every hour in the 90 days after a sitting begins while papers are missing. Addresses are always made from the id.
- `bagr-core/src/update.rs`: new versions of the program from the latest GitHub release, kept in `%LOCALAPPDATA%\Bagrut DB\update`,
  installed after the window closes. Only an installed copy does this (`bagr-app/src/updates.rs`).
- `data/changelog.json`: what is new in each version, newest first. The page `מה חדש` adds the exams of the supplement to it.
- User state (tag edits, saved sheets, theme) is JSON in `%APPDATA%\Bagrut DB\`, override with `$BAGRUT_DB_STATE`.
  Tag edits are an overlay; the shipped tags are never modified.

## Order

1 and 2 run together. 3 follows 2. 4 follows 3, in batches. 5a and 5b can start as soon as a few exams have
question files. 5c follows 1, 5a and 5b. 6 and 7 come last.

## Rust crate boundaries

- `bagr-core`: no UI, no PDF. `geom` and `sheet` hold the shared types. Loading and embedding of metadata,
  filters and search, tag overlay, sheet operations (add, move, remove, renumber, defaults), user state, downloads.
- `bagr-pdf`: depends on `bagr-core` types only. Input is a `Sheet` plus a resolver from question id to
  (PDF path, segments, source label). It knows nothing about manifests or folders.
  The live preview is the real export rendered back, so preview and PDF cannot disagree.
- `bagr-app`: UI only; logic worth testing belongs in the other two.

## Notes from bagr-core for the UI author

- Save `SheetDoc`, not `Sheet` (it adds a name and the skipped numbers). Save string ids, not `ExamIx`/`QuestionIx`.
- `Placement::Auto` files a question under the same-numbered chapter with number max+1; offer `renumber()` when `needs_renumbering()`.
- `set_number` on commit, not per key; `end_typing()` on blur. `suggested_instructions()` only suggests.
- `fields` include their colon (`שם:`); bagr-pdf must not add one.
- Tag edits also apply to identical twins; a twin is hidden only when its counterpart also matches.
- `download` blocks: run it on a thread. If a `load_*` returns `Err`, do not save over that file.

## data/solutions.json

`solutions`: `exam_id`, `url`, `bytes`, `sha256`, `pages`, `kind` (`final-answers` | `full`), `questions` (number to 0-based
start page), `show_pages` `[first, last]` 0-based inclusive, optional `show_bottom` (points from the top of the last shown page).
`missing`: exam ids with none found.
`parts`: question number to segments (same format as a question's) that hold its answer and nothing else; made by
`tools/cut/answers.py`, required for every question in `questions`. The reprinted question in full solutions is left out.
`small`: question number to a list of such segments, one per small question; made by `tools/cut/small.py`.

- 15 files also hold answers for versions ב and ג, whose numbers differ. Only `show_pages` may ever be shown.
- An exam without a solution can still answer a question through its identical twin (`same_as`) when the twin's exam has one.

## Notes from bagr-pdf for the UI author

- `crates/bagr-pdf/README.md` has the API. `export(&sheet, &resolver, &store)` gives `Exported { layout, pdf() }`; about 17 ms.
- Unavailable questions print a placeholder: check `Layout::missing` and `missing_answers` before saving or printing.
- `Layout::{find, hit}` map items to places on a page and back. `BitmapCache` is memory-bounded.
- Exams of the user (`bagr-core/src/own.rs`): `%LOCALAPPDATA%\Bagrut DB\own\own-<ms>.pdf` and `.json` (name, units, boxes,
  guessed tags). `merge` adds them to the archive after the supplement, `Exam.own` holds the name. They have no code column,
  so the table shows them in a strip above it. Question ids never change when boxes are edited, so tests keep working.
  `bagr_cut::cut_whole` finds the questions: in a sample of 152 archive exams the count was right for all 116 from 2011
  on, and for 11 of 36 older ones; the rest, and scans, are drawn by hand.
- Printing: the app has its own screen (`src/screens/my_test/print.rs`); see "Printing" in the README of bagr-pdf.
