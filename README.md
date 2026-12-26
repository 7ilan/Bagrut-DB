# Bagrut DB

A Windows program for browsing Israeli maths bagrut exams and building your own tests out of their questions.
It has all the 5, 4 and 3 unit papers that could be found on the Ministry's site: 722 exams from 2003 to 2026 (205, 205 and
312), 4423 questions, each tagged by topic and content, and the official answers of 316 of the exams.

## Run it

Run the installer, `dist/Bagrut-DB-Setup-….exe`, or double-click `dist/bagrut-db.exe`, which works without installing.

1. In the table, click a bagrut, or first search for something such as `אליפסה`.
2. Click `הוספה למבחן` beside any question you want.
3. In the tab `המבחן שלי`, change titles by clicking them on the page, drag questions to reorder them, click a number to
   change it, and save as PDF or print.

Everything is saved by itself, and Ctrl+Z undoes.

## Where things are

| What | Where |
|---|---|
| Your tests, your tag changes, settings | `%APPDATA%\Bagrut DB`. Copy this folder to back them up. |
| Exam and solution PDFs | `data/pdf` and `data/solutions` in this folder. The program finds them as long as it is somewhere inside this folder. |
| PDFs it downloads by itself | `%LOCALAPPDATA%\Bagrut DB` |

If you move only the exe elsewhere, it still works: it downloads each exam from the Ministry's site when you open it,
or all of them from the settings screen.

## Build it

Needs Rust (MSVC) and the Visual Studio Build Tools.

```sh
cargo build --release
mkdir -p dist && cp target/release/bagrut-db.exe dist/
cargo test
```

### Make the installer

Needs [Inno Setup 6](https://jrsoftware.org/isinfo.php). It packs `dist/bagrut-db.exe` and takes its version from it
(`version` in `Cargo.toml`):

```sh
"$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe" installer/bagrut-db.iss
```

It installs for the current user, without an administrator password. The exam PDFs are not inside. Uninstalling keeps your
tests and settings and asks about the downloaded exams.

## Get the PDFs again

They are not in git. Either use the settings screen of the program, or, with Python 3 (`pip install pypdfium2`):

```sh
python -I tools/fetch.py
python -I tools/fetch_solutions.py
```

## Before you share it

- The exams and solutions belong to the State of Israel. Do not give out the PDFs, or a program with them inside, without
  the Ministry's written permission. What may go on GitHub: `docs/legal.md`.
- The window is made with [Slint](https://slint.dev) under its royalty-free licence, which asks for the Slint badge in the
  settings screen. Leave it there.
- The fonts Rubik and David Libre are under the SIL Open Font License; its text is in `design/fonts/OFL.txt` and must go
  with the fonts.

For developers: `BRIEF.md` (what was asked), `STATUS.md` (where things stand), `docs/design.md`, `crates/*/README.md`.
