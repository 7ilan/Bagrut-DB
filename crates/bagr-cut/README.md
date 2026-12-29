# bagr-cut

Splits a new maths bagrut paper into questions on the user's computer, finds the final answers, and guesses tags.
Pure Rust on `hayro`, which `bagr-pdf` already brings. It is the port of `tools/cut/` for the papers of 2021 and later.

```rust
let cut = bagr_cut::cut(&exam_pdf, "35572-2027-1", &taxonomy)?;        // Cut { questions, tags, pages, text_layer, code, year, month }
let found = bagr_cut::answers(&solution_pdf, &cut.questions)?;         // Answers { parts, questions, show_pages }
```

- `questions` is a `QuestionFile` and `tags` a `TagFile`, exactly as in `data/`. `same_as` stays empty.
- Both calls block (0.2 to 1 s, up to 3 threads of about 40 MB each): call them from a background thread.
- `code`, `year`, `month` are what the paper says about itself. Compare them with the address it came from.
- `review` of a question not empty: a person should look at the cut. `Err`: show the PDF, but no questions.
- Files of 2004 to 2010 (8-bit Hebrew fonts) and papers whose words are drawings are refused or flagged.

## How it works

| File | What it does |
|---|---|
| `page.rs` | characters, lines, rules and ink of a page, from one drawing pass and one reading pass of hayro |
| `ink.rs` | the ink map, one bit per pixel, 4 pixels per point |
| `booklet.rs` | takes squared answer paper and edge patterns of the 3-unit booklets out |
| `finder.rs` | question numbers, column, the walk down the pages, segments; then `doubts`, which looks for lost words |
| `answers.rs` | tables of final answers; only version א; whatever does not add up is left out |
| `tags.rs`, `model.bin` | word weights (45 KB) learned by `tools/train.py`; every tag gets low confidence |
| `title_page.rs` | code, year and sitting |

## Checked against `data/`

Every third exam of 2021 to 2026 was put aside while the rules were written (`held_out` in the example).
"Right" means the same pages, every edge within 3 points and no letter lost.

| | seen | held out |
|---|---|---|
| Questions right | 957 of 958 | 475 of 482 |
| Questions with lost letters | 0 | 0 |
| Answers right | 864 of 865 | 404 of 404 |

The other question in each group is cut better here: the last line of 35372-2022-1 q2 and 35182-2023-1 q6 is cut
through in `data/questions`. The six held-out questions left are 35172-2024-1, whose words are drawings; it is refused.
The one other answer is 3.8 points narrower than an edge that was set by hand.

Tags, learned from exams up to 2024 and measured on 2025 and 2026 (528 questions): main topic right 93%; contents 89%
precision, 82% recall. The shipped weights are learned from all exams. Rare or badly guessed tags are left out.

    cargo run --release -p bagr-cut --example compare -- cut --held -v      # also: answers, tags, json, lines, features
    cargo test --release -p bagr-cut                                        # tests/files.rs passes at once without the PDFs

To learn again: `compare features all > features.json`, then `python tools/train.py features.json` (needs scikit-learn).
