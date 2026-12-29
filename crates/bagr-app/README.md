# bagr-app: the window

`bagrut-db.exe`. Slint draws it, `bagr-core` knows the archive and the test being built, `bagr-pdf` draws and exports
PDFs. The look is decided in `docs/design.md`; its tokens are in `ui/theme.slint`.

## Who owns what

| Screen | Yours to rewrite | Shortcuts |
|---|---|---|
| Table and filters | `ui/screens/table.slint`, `src/screens/table.rs` | `on_key` |
| Exam tab, tags, solutions | `ui/screens/exam.slint`, `src/screens/exam.rs` | `on_key` |
| `המבחן שלי`, preview, export, print | `ui/screens/my-test.slint`, `src/screens/my_test.rs` | `on_key` |
| Add an exam of the user | `ui/screens/own.slint`, `src/screens/own.rs`, boxes in `own/boxes.rs` | `on_key`, before the window shortcuts |
| Settings, about | `ui/screens/settings.slint`, `src/screens/settings.rs` | |
| What is new | `ui/screens/changelog.slint`, `src/screens/changelog.rs` | |

What is in them now is a stub that shows how it is done. Keep the names `TableScreen`/`TableView`,
`ExamScreen`/`ExamView`, `TestScreen`/`TestView`, because `ui/app.slint` uses them, and `focus-search()` on the table.
Everything else is shared: change it only for a bug or an addition that breaks nobody. More files for one screen go
beside it (`ui/screens/table-*.slint`, `src/screens/table/…`).

A `.slint` screen has a `global …View` for its data and callbacks, exported again in `ui/app.slint`. Its Rust module has

- `wire(&App)`: once, connects the callbacks;
- `on_event(&App, &Event)`: hears everything that changes, also while another screen is on show;
- `on_key(…) -> bool`: keys that no field, button or window shortcut used, while the screen is on show.

## App (`src/app.rs`)

A cheap handle for the UI thread. Read with `library()`, `filter()`, `results()`, `test()`, `settings()`, `tabs()`. All but the last
return a borrow: **drop it before calling anything that edits**. Until `Event::Ready` the archive is empty.

Change things only like this, so that saving, undo and the other screens follow:

```rust
app.edit_filter(|f| f.text = text);              // → FilterChanged
app.edit_test(|test, lib| test.set_title(title)); // → TestChanged, saved, undoable
app.edit_tags(q, |lib| lib.set_contents(q, tags)); // → TagsChanged, FilterChanged, saved
app.edit_settings(|s| s.export_dir = Some(dir));  // saved
```

- Questions: `add_to_test`, `remove_from_test` (with an undo toast), `in_test`, `undo`, `redo`.
- Tabs: `open_exam(exam, background)`, `show(Content::Settings, false)`, `activate(TEST)`, `close_tab`. The exam screen
  exists once and is filled again on `TabActivated`; keep what a tab must remember by `TabId`, drop it on `TabClosed`.
- Pictures: `picture(Subject::Question(q), app.physical(width), |app, result| …)` returns a `Ticket`. **Keep it; dropping
  it cancels.** Ask only for what is near the visible part, newest first. `done` runs at once if the picture is cached, so
  hold no borrow while asking. `Subject::SolutionPage` refuses pages that must not be shown.
- Files: `has_pdf`, `fetch` (downloads, urgent) → `PdfArrived` or `PdfFailed`. `fetch_missing` for everything.
- `Event::ArchiveChanged`: exams were added while the program runs, and every `ExamIx` and `QuestionIx` has a new value; anything
  that keeps one must take the new one from the event. `updates.rs` looks for new exams and versions, `cutter.rs` reads their PDFs.
- Slow work: `spawn(|| work, |app, result| …)`. For the preview and export move `test_sources()`, a clone of
  `test().sheet()` and `pdf_files()` into it, call `bagr_pdf::export`, and show pages with `Subject::TestPage`.
  `frame::handle()` is the window that owns the dialogs of Windows.
- Messages: `toast(text)`, `toast_with(text, "ביטול", |app| …)`.
- Numbers in Hebrew text: `words::num`, `words::questions`, `words::exams`.

## Components (`ui/components/all.slint`)

`Txt Icon Pressable Card Spinner EmptyState` · `Btn TextBtn IconBtn` · `Chip Tag CheckRow Segmented Dropdown Popover` ·
`ScrollArea` · `HebrewField` · `RangeSlider` (in `range-slider.slint`).

- Titles that may be long and mix Hebrew with Latin: `FitTxt`. Slint's own `overflow: elide` cuts the wrong end of them.
- `HebrewField` is the only text field; never use Slint's `TextInput` or `LineEdit`. `edited` fires on every change,
  `finished` when the focus leaves. Set `text` from outside at any time; it keeps the caret if the text is the same.
  Typing cuts a one-way binding `text: x`, as any assignment does in Slint: use `text <=> x`, or `changed x => { field.text = x; }`.
- Slint does not mirror layouts. Place things from the right with `x: parent.width - …`, and declare them in reading order,
  because the Tab key follows the declaration. A `HorizontalLayout` runs from left to right.
- Colours, radii, sizes and durations come from `Theme`, easing from `Motion`.
- Text size: write every length that holds or surrounds interface text as `Theme.u(12px)`; the `Theme.text-*` sizes already grow.
  Leave pages, question pictures and the title bar in plain px.
- Table zoom: `src/screens/table/zoom.rs` decides every size (`TableSize`) and holds the fit and anchor maths; the grid only
  draws it. Ctrl+wheel is caught in `src/frame.rs` while the table is on show.
- Everything clickable is a `Pressable`, which brings keyboard, focus ring, tooltip and accessibility. Give it a `label` and
  an `element-id`.
- A property with a binding that changes for ever (`animation-tick`) costs CPU while idle: put it behind an `if`.
- A card with a shadow may move in an animation but should not change size.
- Pictures of exams take much memory. Drop tickets and clear `image`s that are far from the visible part.
- Inside a component, properties it inherits need `self.` or `root.`.

## Testing

`cargo test -p bagr-app`, and the real window, driven by a script without touching the mouse, the keyboard, the clipboard
or your own data:

```sh
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16   # much faster builds
cargo build --release -p bagr-app --features harness
BAGRUT_DB_STATE=/some/empty/folder BAGRUT_DB_SCRIPT=script.txt target/release/bagrut-db.exe
```

```text
theme light
open 35572-2023-8
wait 800
click add-0
expect tab-test המבחן שלי
click tab-table
click search
type אליפסה
exact search אליפסה
key ctrl+z
ids exam-
shot table.png
```

For the test tab: `add QUESTION_ID`, `press|move|release X Y` for dragging, `latency` (last change to updated pages),
`export FILE.pdf` without the dialog, and `dialog ok|cancel` for an open dialog of this process. **`dialog ok` in the
save dialog writes a real file**, to `export_dir` of settings.json or else the user's Documents: put `export_dir` in
the state folder first. In a harness build the print screen sends only to a "printer" that makes a PDF, never to paper;
`BAGRUT_DB_PRINTERS=none|slow|fail` shows what cannot be had on every computer. With `BAGRUT_DB_PRINT_TO=file.pdf` Microsoft Print
to PDF writes there without asking.

`archive FILE.json` puts another archive in while the program runs (the format of `BAGRUT_DB_BUNDLE`).

A harness build starts without the opening animation (`ui/screens/splash.slint`); `BAGRUT_DB_SPLASH=1` shows it.

`text-size PERCENT`, `zoom PERCENT|fit`, `ctrl-wheel X Y NOTCHES`, `view` (prints the table's zoom and sizes) and
`paint-time table|zoom` are for the table and the text size.

`click ID` presses at the middle of the element, but **inside a popup the positions are relative to the popup**, so it
misses: use `click-at X Y` there, with the place read from a screenshot. `smallest` prints the smallest window size.

### Updates

A harness build looks for nothing by itself. With `BAGRUT_DB_SERVER=http://127.0.0.1:PORT` it asks `tools/update_server.py`
instead of GitHub and the Ministry, as soon as the archive is loaded. Set `LOCALAPPDATA` to an empty folder too, because new exams
are kept there, and `BAGRUT_DB_TODAY=2027-03-22` for a day on which new exams can exist. It counts as installed only if `BAGRUT_DB_APP_ID` names an installation of the folder it runs from; build such an
installer with `ISCC /DId=... /DName=... /DSource=...`, never with the real id. `changelog` opens the page `מה חדש`.

The exit code is 1 if a line failed. `ids` lists what can be clicked; an unknown command prints all of them, and
`src/harness.rs` explains them. `frames MS COMMAND` lists every frame that a command causes, `frame-time COMMAND` prints how long an input takes to reach the screen. `expect` compares the value, or the label if there is none, with a part of the text;
`exact` the whole value. The window opens behind the others.

| Variable | |
|---|---|
| `BAGRUT_DB_STATE` | folder for the user's work instead of the real one |
| `BAGRUT_DB_DATA` | folder with the PDFs; needed when the exe is outside the project |
| `BAGRUT_DB_SERVER`, `BAGRUT_DB_TODAY`, `BAGRUT_DB_APP_ID` | harness only, see "Updates" |
| `BAGRUT_DB_BUNDLE` | harness only: a JSON archive instead of the built-in one, like the `bundle.json` that bagr-core's build writes |
| `BAGRUT_DB_RENDERER` | `software` or `femtovg`; also `"renderer"` in settings.json |
| `BAGRUT_DB_FRAME` | `system` = the title bar of Windows |

## How it hangs together

`shell.rs` starts, shows the window, then `App::load` reads everything on a thread. `frame.rs` is the title bar: Windows
still does moving, resizing and snapping. `saver.rs` writes 0.7 s after a change and before closing. A file that is damaged is
set aside and reported; one that cannot be read is never overwritten. `pictures.rs`, `downloads.rs` and the saver sleep
when there is nothing to do, and so must everything else: the idle window uses no CPU.
