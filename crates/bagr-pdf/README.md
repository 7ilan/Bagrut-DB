# bagr-pdf

Page and question rendering, sheet layout, vector PDF export, live preview and printing for Bagrut DB.

## Engine: hayro (rendering) and krilla (writing), both pure Rust

Compared on all 511 pages of the 101 exams (2004 to 2026) at 1000 px width, hayro 0.10 against pdfium (pypdfium2):

| | hayro | pdfium |
|---|---|---|
| Glyphs, formulas, figures | same as pdfium; the pages with the largest pixel differences were checked by eye and differ only in the weight of hairlines | reference |
| Time per page | mostly 5 to 15 ms | mostly 10 to 100 ms through Python, on a busy machine |
| Shipping | inside the exe | `pdfium.dll`, 7 MB, beside the exe |

The times are not a controlled benchmark. hayro was chosen because the output is equal and the app stays a single file.
All exams embed their fonts, apart from a few blanks and marks in 2004-2006 files that use a standard font.

krilla embeds an exam page as a Form XObject, once per page, however often it is used. Because krilla 0.8 uses an older
`hayro-syntax`, two versions of the PDF parser are linked. The release example exe with everything is 8 MB.

## How a sheet is made

`layout` -> drawing instructions and item rectangles; `export` -> PDF bytes; `BitmapCache::sheet_page` -> pages drawn
from those bytes, so preview and file cannot differ. The cache key is what a page shows: an edit redraws only pages
that changed.

- Exam regions are clipped, and each mask is one more clip path. Nothing is rasterised or painted over.
- `Scaling::FillWidth` scales each segment by its own column; `SameType` uses the widest column on the sheet for all.
- A question that is taller than a page is split between segments or in a white gap of at least 4.5 pt.
- Letters David Libre lacks (Greek, some signs) come from Times New Roman of the system.

- `Options.answers` adds the official answers on pages of their own (`Layout::answers_from`), short ones in two columns,
  all in one type size. They are cut from the Ministry's files that `Resolver::answer` names.

## Printing

`print::printers()` lists, `print::abilities(name)` says what one can do, and `PrintJob` sends. All three may block for
seconds and belong on another thread. `print::order` is the order of the sides, with empty backs so that the answers and
every copy begin on a new sheet. Pages go out as pictures of up to 600 dpi, in bands that end between two lines.

## Known limits

- An embedded page keeps its hidden text, so searching or "select all" in the PDF also finds text outside the cut.
- A heading and question that together are taller than a page are split, even if the question alone would fit.
- Printing is tested through Microsoft Print to PDF, and what other printers can do only by asking them; no test sends a
  job to a printer of paper. Two-sided output has not been seen on paper.

## Try it

    cargo run --release -p bagr-pdf --example sheet_to_pdf -- crates/bagr-pdf/examples/sheet.json out.pdf

Tests that need the exams (`data/pdf`) say so and pass when these are absent.

## Font

David Libre, SIL Open Font License 1.1, see `assets/fonts/OFL.txt`. It is close to the type of the exams.
