# Bagrut DB: design spec

Interactive reference: `design/mockup.html` (open in a browser; URL options are listed at the top of the file).
Screenshots of every state: `design/screenshots/`. Where this file and the mockup disagree, this file wins.
The mockup uses the project's real exams, tags and solution coverage. Question pictures load from `data/cuts` when it
exists; without it, grey lines stand in. The 3 and 4 unit papers in `all=1` are invented, to test many columns.

## Idea

A maths notebook and a school board. Light theme = squared paper with green ink. Dark theme = green board with chalk.
Every accent colour has one job, everywhere:

| Colour | Means | Never used for |
|---|---|---|
| Green ink (`accent`) | things you do, and "already in my test" | decoration |
| Marker yellow (`mark`) | "this matches your filter" | warnings, buttons |
| Blue pen (`pen`) | "someone should check this" (doubtful tag), keyboard focus | links |
| Red (`danger`) | window close hover, errors, destructive confirm | anything else |

The signature element is the **marker**: a search draws marker yellow behind the answer, in the table, on the question box and on the tag.

## How it works, in one paragraph

The first tab is a table of every bagrut. Click one and it opens in its own tab. In it, every question sits in its own
box with a button that says `הוספה למבחן`. The last tab, `המבחן שלי`, is the test being built. That is all there is to learn.

Words, everywhere: **בגרות** is an exam from the archive, **המבחן שלי** is the test being built, **שאלון** is only the paper
code. Do not use "דף", "ארכיון" or "גיליון" in the interface. Prefer a word to an icon. If something needs a legend, change it.

## Colour tokens

| Token | Light | Dark | Use |
|---|---|---|---|
| `bg` | `#EDF2EF` | `#0F1714` | window and tab bar |
| `side` | `#F7FAF8` | `#151E1A` | filters, side lists, opened parts of a box |
| `surface` | `#FFFFFF` | `#18221E` | main surface, table, boxes |
| `raised` | `#FFFFFF` | `#212E29` | dragged row |
| `well` | `#E2EAE6` | `#0B120F` | segmented control, tags, exam tabs |
| `hover` | `#F0F5F2` | `#212D28` | hover fill |
| `desk` | `#E4EBE7` | `#111A16` | behind pages |
| `grid` | `#D8E2DD` | `#18231F` | squares on the desk |
| `line` | `#DBE4DF` | `#2A3832` | dividing rules |
| `line2` | `#BFCDC6` | `#42534C` | button and cell outlines, year rules |
| `hair` | `#EAF0ED` | `#222E29` | reserve: very light rule |
| `cell` | `#CDE6DD` | `#24493F` | exam button in the table |
| `cellline` | `#4B8A79` | `#56957F` | its outline |
| `cellmark` | `#FFF4BF` | `#3B3617` | exam button with a match |
| `cellmarkline` | `#9A7D00` | `#B79F2E` | its outline |
| `ctl` | `#7F9189` | `#74867E` | checkbox outline, switch off, grips |
| `ink` | `#17231E` | `#E9F0EC` | text |
| `ink2` | `#465650` | `#B4C2BB` | secondary text, icons |
| `ink3` | `#5F6F68` | `#8FA098` | counts, hints, no match |
| `accent` | `#14695A` | `#6CC7AE` | primary buttons, hovered exam |
| `accent2` | `#0E5548` | `#86D6C0` | primary hover |
| `accentink` | `#14695A` | `#7FD3BC` | green text and links |
| `on` | `#FFFFFF` | `#06201A` | text on accent |
| `soft` | `#DCEEE8` | `#1D3D34` | selected fill, input halo |
| `mark` | `#FFE24A` | `#F3DA55` | search match |
| `onmark` | `#332B00` | `#2A2300` | text on a match |
| `markline` | `#D9B400` | `#D6BC3A` | outline of a match |
| `bars` | `#8FB8AC` | `#3F7365` | reserve: quiet green |
| `pen` | `#2B5CA8` | `#8DB4F0` | doubtful, focus ring |
| `pensoft` | `#EDF3FC` | `#1A2738` | doubtful note fill |
| `penline` | `#BCD0EE` | `#35507A` | doubtful note border |
| `danger` | `#B3363B` | `#F08A8C` | errors, close hover |
| `ondanger` | `#FFFFFF` | `#2B0A0B` | text on danger |
| `skel` | `#DDE5E1` | `#33433C` | placeholder lines |
| `tbg` | `#17231E` | `#E9F0EC` | toast fill |
| `tink` | `#F2F7F4` | `#17231E` | toast text |
| `tact` | `#8FDCC6` | `#14695A` | toast action |

Exam and sheet pages are white paper (`#FFFFFF`, ink `#16201C`) in both themes, because they show what will be printed.

### Contrast (WCAG ratio, measured)

Text needs 4.5, control outlines need 3.

| Pair | Light | Dark |
|---|---|---|
| `ink` on `surface` | 16.2 | 14.1 |
| `ink2` on `surface` | 7.8 | 8.8 |
| `ink2` on `hover` | 7.0 | 7.7 |
| `ink2` on `well` | 6.3 | 10.3 |
| `ink3` on `surface` | 5.3 | 5.9 |
| `ink3` on `hover` | 4.8 | 5.2 |
| `ink3` on `bg` | 4.7 | 6.6 |
| `ink3` on `side` | 5.0 | 6.2 |
| `accentink` on `side` | 6.2 | 9.7 |
| `on` on `accent` | 6.6 | 8.5 |
| `on` on `accent2` | 8.7 | 10.1 |
| `accentink` on `surface` | 6.6 | 9.3 |
| `accentink` on `soft` | 5.5 | 6.8 |
| `accentink` on `hover` | 6.0 | 8.1 |
| `onmark` on `mark` | 10.9 | 11.2 |
| `pen` on `surface` | 6.6 | 7.7 |
| `pen` on `pensoft` | 5.9 | 7.1 |
| `ink` on `pensoft` | 14.5 | 13.0 |
| `ondanger` on `danger` | 6.0 | 7.6 |
| `tact` on `tbg` | 10.2 | 5.7 |
| `ctl` on `surface` | 3.3 | 4.2 |
| `accent` on `surface` | 6.6 | 8.1 |
| `cellline` on `surface` | 4.0 | 4.7 |
| `cellline` on `hover` | 3.7 | 4.1 |
| `ink` on `cell` | 12.3 | 8.6 |
| `ink2` on `cell` | 5.9 | 5.4 |
| `cellmarkline` on `surface` | 4.0 | 6.2 |
| `ink2` on `cellmark` | 7.0 | 6.6 |
| `mark` on `accent` | 5.1 | 1.4 |

`mark` on `accent` is only 1.4 in dark, so never put one on the other. `line`, `line2` and `hair` are decorative. State is never
shown by colour alone: a match says how many questions, an added question says `נוסף` with a check, a doubtful tag says so in words.

## Type

UI font **Rubik** 400 and 700 (`design/fonts`, OFL, licence beside it). It has Hebrew, Latin and tabular digits: turn on
`tnum` everywhere. Sheet and exam pages use **David Libre** 400 and 700. Embed all four files in the exe (about 520 KB).
No other weights: do not fake a semibold. Fallback: Segoe UI, then David.

| Role | Size / line | Weight |
|---|---|---|
| Screen title | 20 / 28 | 700 |
| Year label, paper code | 20 / 24 | 700 |
| Empty-state title | 18 / 26 | 700 |
| App name, panel title, question number and topic | 16 / 24 | 700, topic 400 |
| Body, buttons, inputs | 14 / 20 | 400, 700 on primary |
| Filters, small text buttons, section titles | 13 / 18 | 400, 700 on section titles |
| Secondary, counts, tags | 12 / 16 | 400 |

Nothing below 12. Sheet page at A4: title 23, chapter 17, question title 14.5, body 13.5, `בהצלחה!` 26 (units: page width / 600).

### Text size

A setting: 100, 115, 130 or 150%. It enlarges the text of the interface and, with it, buttons, fields, paddings and side panes.
It never touches exam and question pictures, the pages of the test, the PDF or the print. The title bar keeps its height.
The sizes in this document are those at 100%.

## Space, shape, depth

- Spacing: 4, 6, 8, 12, 16, 20, 24. Window edge 12, padding 16 to 20.
- Radii: main surface 16, question box and toast 14, tab 12 (top corners only), search and segmented control 11, button and exam cell 10, icon button and number tile 8, tag 7, checkbox 5. Filter pills are fully round. Paper 3.
- One rounded surface holds the whole screen. Inside it, areas are divided by 1 px `line` rules, not by separate cards. Icons are 20 px, or 16 px inside text buttons.

| Shadow | Light | Dark | Used by |
|---|---|---|---|
| sh0 | 0 1 2, 6% | none | main surface |
| sh1 | 0 1 3, 18% | 0 1 3, 53% | question box, hovered exam cell, selected segment |
| sh2 | 0 4 16, 14% | 0 4 16, 47% | paper, dragged row |
| sh3 | 0 12 36, 22% | 0 12 36, 67% | toast |

Values are x, y, blur, opacity. Shadow colour is `#173028` in light and `#000000` in dark.

## Window and tabs

Right to left. A 52 high bar, then one rounded surface with 12 around it. The active tab joins the surface: same fill, no line between them.

| Position | Tab | Closable |
|---|---|---|
| First, at the right | the logo and `Bagrut DB`: the table, the main page | no |
| Next, in the order opened | each open exam: `572 · קיץ 2023 ב׳` | yes |
| Last, pinned at the left | `המבחן שלי` with a count of its questions | no |

- Opening an exam that is already open goes to its tab. Closing the active tab goes to the one after it, else the one before.
- Every tab keeps its own scroll place, filters included. Opening an exam from the table again starts it at the first match.
- Exam tabs are 190 wide and shrink to 150 (13 px type), where `582 • קיץ 2018 ב׳` still fits in full; then the strip scrolls. Only the exam tabs shrink, never the two fixed ones.
- Restore open tabs on the next start.
- Window buttons sit at the far left, close outermost, after the theme button. If the toolkit cannot draw its own title bar well (snap layouts, resize edges, caption hit-testing), keep the system title bar and put the tab bar under it.
- Minimum window 1024 x 600 (a 1080p screen at 150% has about 670 above the taskbar), default 1440 x 900. Nothing hides: there are no drawers.

## Screen 1: כל הבגרויות

Filters at the right (256; 232 below 1200), table in the rest.

### Table

- **Rows** are sittings, newest first, grouped by year. Year column 86, sitting column 86 (`קיץ`, `קיץ` with a small `מועד ב׳`, `חורף`). Row height 52.
- **Columns are papers, one per code.** Header: the last three digits large (`572`), under it the units and the years it ran (`5 יח׳ 2022–2026`). The years explain the empty stretches. The full code is the tooltip.
- Order: units ascending, and inside a unit the newest paper first, so the top rows are filled next to their labels. With more than one unit, a band above the codes names the units and the header keeps only the years.
- Columns share the width, at least 96 each, then the table scrolls sideways. Header, year and sitting stay in place.
- A paper that did not exist in that sitting is blank: no box, no dash.
- Rules between rows: `yearline`, 2 px, above each year, under everything; `sittingline`, 1 px, between the sittings of a year, only
  as far as the year column. Both are rounded to whole pixels of the screen, so they are sharp at every zoom and scale.
- Colour says the level: 5, 4 and 3 units have their own button fill, outline, hover and heading (`u5`, `u4`, `u3`). The same colour is
  under the number in the units filter. A match is always marker yellow and one that does not match has no level colour.

### Zoom

The table is laid out again at every zoom; it is not a magnified picture. Rows, columns, buttons and text get new sizes, and
the columns still share the full width. As it shrinks, words give way: two lines, then one line, then a number with a check for
an official solution, and years become `22–26`. The full wording is then in the tooltip. Text never goes below 12.

- Control at the left of the title: `התאמה לרוחב`, minus, percent (a click returns to 100%), plus.
- `התאמה לרוחב` stays on and follows the window, the filters and the text size. It goes up to 150%, and down only as far as
  the text and a 36 wide column allow; past that the table scrolls sideways.
- Ctrl+wheel keeps the exam under the pointer in place. No animation: a frame of the full table takes about 30 ms.
- Zoom and fit are saved. Zoom multiplies the text size.

### Exam cell

The whole cell is one button. Rest: `cell` fill, `cellline` outline, `5 שאלות`, and `יש פתרון` in small text if there is an official solution. Nothing is shown when there is none.
Hover or keyboard focus: filled `accent` with the single word `פתיחה`. Click opens the tab. Ctrl+click or middle click opens it in the background.
Below 136 wide the two texts stack.

| With a search on | Cell |
|---|---|
| Matches | `cellmark` fill, `cellmarkline` outline, count on a marker: `2 שאלות` |
| No match, same row as one | `side` fill, `ctl` outline, its number of questions in `ink3`; still opens |
| Row with no match at all | hidden |

While an exam is downloading, a 3 px bar runs along the bottom of its cell. A cell that is not downloaded yet looks normal; opening it fetches it first.

### Filters

Heading `מה מחפשים?`, then: search field, units (only when there is more than one), `מה יש בשאלה` (ten common contents as pills, `עוד…` shows all), topic with counts, years slider, sitting, and two checkboxes: only with an official solution, only doubtful tags.

- The search field matches topics, contents, the one-line summaries and nothing else. All words must match.
- Contents combine with AND, topics with OR, groups with AND. A topic count ignores the topic choice itself. Zero counts go `ink3` and stay clickable.
- The title above the table is the answer in words: `אליפסה: 39 שאלות ב־37 בגרויות`, with one `ניקוי החיפוש` button. With no search it says what to do: `לוחצים על בגרות כדי לראות את השאלות שלה`.
- Identical questions in two papers are counted in both, so the title equals the sum of the cells.

## Screen 2: a bagrut tab

Header: `בגרות קיץ 2023, מועד ב׳`, under it paper, units and number of questions. With a search on, a marker label says how many of its questions match.
Under it, a squared desk (24 px grid, `grid` on `desk`) with one column of question boxes, at most 860 wide, 18 apart, chapter names between them. At the left, `המבחן שלי` (280; 224 below 1200).

### Question box

1. **Head**: `שאלה 1`, the topic, up to five tags with `ועוד 3`, and at the left the button.
2. **The question** on white, in both themes. Scale by the text column width, never by the question's own ink.
3. **Foot**: small text buttons. `הצגת הפתרון` or `הצגת התשובה` (when only final answers exist) opens the official solution inside the box. `עריכת תגיות`. A doubtful tag adds `תיוג לא ודאי, כדאי לבדוק` in blue at the far side. With no solution there is simply no button.

**The button** is 150 x 36, primary: `הוספה למבחן`. After a click it becomes `נוסף ✓` in `soft` with `ביטול` under it, in the same place. An identical question from another paper shows as added too.

**Matching boxes** have a 3 px marker outline, and the matching tag comes first, in yellow. On opening, the tab scrolls to the first match.

**Tag editing** opens in the box: each tag gets a remove button, a field suggests tags from the taxonomy only, Enter takes the first. A doubtful question also shows the reason and `התיוג נכון`. Edits save at once.

**`המבחן שלי` at the side** is only a list of what was added (number, title, source) and `מעבר למבחן שלי`. It is there so that adding has a visible result. It is not on the table screen, where nothing can be added.

## Screen 3: המבחן שלי

The A4 preview at the left of centre, the list and the options beside it (320; 288 below 1200). `הדפסה` and `שמירה כ־PDF` in the header.

- Titles are edited on the page. Editable text has a thin green outline at all times, so it is clear what can be changed; the outline is never printed.
- Drag a question by its grip. The numbers stay in place while the questions move, so a deliberate gap (1, 3, 4) survives. Click a number to change it; the questions right after it move on if their numbers would collide (3 instead of 2 in 1, 2, 3, 4 gives 1, 3, 4, 5). A question dropped into another chapter joins it.
- A new question goes to the end of its chapter with the next number; later numbers move only when they would collide. `מספור מחדש` appears only when the numbers are not 1, 2, 3.
- Options: how many questions to answer, name and date lines, source beside each question, `בהצלחה!`. The instruction line follows the numbers and the choice.
- Removing shows a toast with `ביטול`.
- Empty: says how to add, with a button to the table.

## Component states

| Component | Rest | Hover | Pressed | Selected | Disabled |
|---|---|---|---|---|---|
| Primary button | `accent`, text `on` | `accent2` | scale 0.98 | | 55% opacity |
| Button | `surface`, `line2` border | `hover` | scale 0.98 | `soft`, `accentink`, check | 55% opacity |
| Exam cell | `line2` outline | `accent`, `פתיחה` | scale 0.98 | | |
| Text button | `accentink` | `soft` | | | not shown |
| Icon button | no fill, `ink2` | `line`, `ink` | `soft` | | not shown |
| Tab | exam: `well`; fixed: no fill | `ink` | | `surface`, bold, `line` border | |
| Segment | `ink2` on `well` | `ink` | | `surface`, bold, sh1 | 55% opacity |
| Filter pill | `line2` border | `hover` | | `mark`, `onmark` | |
| Checkbox row | `ctl` box | row `hover` | | `mark` box, check | |
| Input | `line2` border | `ctl` | | focus: `accent` border, 3 px `soft` halo | |
| List row | none | `hover` | sh2 while dragged | | |

Keyboard focus: a 2 px `pen` ring with a 2 px gap in the surface colour. Only for keyboard focus, not after a click. Text fields use their own halo instead.

Toast: 360 x 48, bottom centre, 32 above the window edge, only for removals: `השאלה הוסרה מהמבחן` with `ביטול`. Five seconds, paused on hover. Adding needs no toast, the button itself answers.
Downloads: one line under the table with progress and `עצירה`, never a blocking dialog.

## Motion

Curve `cubic-bezier(0.2, 0.8, 0.2, 1)` unless noted. Animate position, size and opacity only.

| What | ms |
|---|---|
| Hover fill, button press | 90, linear |
| Switch | 140 |
| Marker drawn behind a count, from the right | 260 |
| Screen change, new tab: fade and 6 px rise | 180 |
| `שאלה 1` label flies from the button to the list | 320 |
| List row arrives | 240 |
| Rows making way while dragging | 160 |
| Toast in | 200 |

- Request frames only while something is moving. At rest there are **zero** timers and zero redraws: no pulsing, no spinner loops, no shimmer. The caret blink is the only exception.
- Download bars redraw when the value changes, at most 4 times a second.
- Only rows on screen animate. Scrolling cancels the marker sweep.
- Reduced motion (Windows "Animation effects" off, `SPI_GETCLIENTAREAANIMATION`): every duration is 0 and nothing flies. The button and list still change.

## Hebrew and numbers

- Isolate each number, code, year and percentage left to right (U+2066 … U+2069) inside Hebrew text.
- `33⅓` **must** be isolated: `⅓` is a neutral character and otherwise jumps to the wrong side of 33. The same goes for ranges such as `1–5` and `2004–2026`.
- `ב־` and `ל־` use the maqaf (U+05BE), `יח׳` the geresh (U+05F3).
- Time runs right to left: 2004 is at the right of the year slider. The first tab is at the right.
- Singular forms are words: `שאלה אחת`, `בגרות אחת`, `עמוד אחד`, not `1 שאלות`.

## Keyboard

| Keys | Action |
|---|---|
| Ctrl+F or Ctrl+K | go to the table and search |
| Arrows | move between exam cells |
| Ctrl+plus / Ctrl+minus / Ctrl+0, Ctrl+wheel | zoom the table (in my test: its preview) |
| Enter | open the exam; in an exam, press the focused button |
| Ctrl+Tab / Ctrl+Shift+Tab | next / previous tab |
| Ctrl+W | close the exam tab |
| Ctrl+Shift+T | reopen the last closed tab |
| Ctrl+1 / Ctrl+9 | table / my test |
| N / Shift+N | next / previous question box; with a search on, the next match |
| Esc | leave a text field, close tag editing, then clear the search |
| Alt+Up / Alt+Down, Delete | move or remove the selected question in my test |
| Ctrl+Z / Ctrl+Y | undo / redo |
| Ctrl+S / Ctrl+P | save as PDF / print |

The mockup implements only Ctrl+F, Ctrl+Tab, Ctrl+W and Enter, and a browser may keep some of them. Match shortcuts on physical keys, so they work in the Hebrew layout.

## Logo

A ב, the first letter of בגרות, sitting on rows of data. The yellow square inside it is the dagesh that turns the letter into a B, and also one marked question. "Bagrut" is in ink, "DB" in green.

| File in `design/logo` | Use |
|---|---|
| `bagrut-db.svg`, `bagrut-db-dark.svg` | master app tile; the dark one is lighter with a hairline edge |
| `bagrut-db-16/20/24/32/40.svg` | small sizes drawn on whole pixels: no grid and no second row |
| `mark-light.svg`, `mark-dark.svg`, `mark-mono.svg` | without the tile |
| `lockup-light.svg`, `lockup-dark.svg` | tile and name, as outlines |
| `png/` | 16 to 1024 |
| `bagrut-db.ico` | 16, 20, 24, 32, 40, 48, 64, 128, 256; for the exe, window and taskbar |

48 and 64 are the 24 and 32 drawings doubled. Keep clear space of one yellow square around it. Do not recolour the square.
UI icons: `design/icons`, own drawings, 20 px grid, 1.6 stroke, `currentColor`.

## Hard to do natively

- **Fixed header plus fixed label columns** with two-way scrolling: draw the table as one custom widget in four clipped regions sharing one scroll offset. Only draw visible rows.
- **Editing titles on the page preview**: put a real text field over the title's rectangle while editing, then re-render. The caret must behave with mixed Hebrew and digits; test this first.
- **Question boxes**: draw only those on screen, and keep each question's rendered image cached at the current width; the heights are known from the question data, so the scroll bar is right before anything is rendered.
- **Marker sweep**: a clip rectangle growing from the right edge, not a scaled texture.
- **Soft shadows**: pre-render each of the three as a nine-slice per theme and scale factor, rather than blurring every frame.
- **Flying label**: needs a layer above everything; drop it if it costs much.
- **Tabular digits**: if the toolkit cannot enable `tnum`, centre numbers in fixed-width boxes.

## Corrections after review (these win over the mockup)

- Filtered table: an exam without matches must not say "אין", which reads as if the exam did not exist. Keep its normal label
  ("5 שאלות"), faded, and still clickable. Only sittings where the paper did not exist are empty.
