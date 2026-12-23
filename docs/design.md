# Bagrut DB: design spec

Interactive reference: `design/mockup.html` (open in a browser; URL options are listed at the top of the file).
Screenshots of every state: `design/screenshots/`. Where this file and the mockup disagree, this file wins.
In the mockup, the list of sittings and the ellipse questions are real. Other tags, counts and which exams have a
solution are placeholders, and so are the 3 and 4 unit papers.

## Idea

A maths notebook and a school board. Light theme = squared paper with green ink. Dark theme = green board with chalk.
Every accent colour has one job, everywhere:

| Colour | Means | Never used for |
|---|---|---|
| Green ink (`accent`) | things you do, and "already on the sheet" | decoration |
| Marker yellow (`mark`) | "this matches your filter" | warnings, buttons |
| Blue pen (`pen`) | "someone should check this" (doubtful tag), keyboard focus | links |
| Red (`danger`) | window close hover, errors, destructive confirm | anything else |

The signature element is the **squared strip**: the questions of an exam are joined squares, like a row of a squared
page. Filtering draws a marker over the matching squares.

## Colour tokens

| Token | Light | Dark | Use |
|---|---|---|---|
| `bg` | `#EDF2EF` | `#0F1714` | window behind panels |
| `surface` | `#FFFFFF` | `#18221E` | panels, table, inputs |
| `raised` | `#FFFFFF` | `#212E29` | popovers, dragged row |
| `well` | `#E2EAE6` | `#0B120F` | segmented control track, tags |
| `hover` | `#F0F5F2` | `#212D28` | hover fill |
| `desk` | `#E4EBE7` | `#111A16` | behind pages |
| `grid` | `#D8E2DD` | `#18231F` | squares on the desk |
| `line` | `#DBE4DF` | `#2A3832` | panel borders, year rules |
| `line2` | `#BFCDC6` | `#42534C` | button and strip borders, dashes |
| `hair` | `#EAF0ED` | `#222E29` | rules between sittings |
| `ctl` | `#7F9189` | `#74867E` | checkbox outline, switch off, grips |
| `ink` | `#17231E` | `#E9F0EC` | text |
| `ink2` | `#465650` | `#B4C2BB` | secondary text, icons |
| `ink3` | `#5F6F68` | `#8FA098` | counts, hints, non-matches |
| `accent` | `#14695A` | `#6CC7AE` | primary, on the sheet |
| `accent2` | `#0E5548` | `#86D6C0` | primary hover |
| `accentink` | `#14695A` | `#7FD3BC` | green text and links |
| `on` | `#FFFFFF` | `#06201A` | text on accent |
| `soft` | `#DCEEE8` | `#1D3D34` | selected fill, input halo |
| `mark` | `#FFE24A` | `#F3DA55` | filter match |
| `onmark` | `#332B00` | `#2A2300` | text and plus tile on a match |
| `markline` | `#D9B400` | `#D6BC3A` | matching bars in the year histogram |
| `bars` | `#8FB8AC` | `#3F7365` | other histogram bars |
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
| `mark` on `accent` | 5.1 | 1.4 |

`mark` on `accent` is only 1.4 in dark, so a match that is already on the sheet never relies on it: it also shows a
check mark. `line`, `line2` and `hair` are decorative. State is never shown by colour alone: match = larger square with
a plus, on the sheet = check mark or short underline, doubtful = ring, no solution = dash.

## Type

UI font **Rubik** 400 and 700 (`design/fonts`, OFL, licence beside it). It has Hebrew, Latin and tabular digits: turn on
`tnum` everywhere. Sheet and exam pages use **David Libre** 400 and 700. Embed all four files in the exe (about 520 KB).
No other weights: do not fake a semibold. Fallback: Segoe UI, then David.

| Role | Size / line | Weight |
|---|---|---|
| Year label | 20 / 24 | 700 |
| View title | 18 / 24 | 700 |
| App name, dock title, empty-state title | 16 / 24 | 700 |
| Body, buttons, inputs | 14 / 20 | 400, 700 on primary |
| Filters, chips, codes, section titles | 13 / 18 | 400, 700 on section titles and question numbers |
| Secondary, counts, legend | 12 / 16 | 400 |

Nothing below 12. Sheet page at A4: title 23, chapter 17, question title 14.5, body 13.5, `בהצלחה!` 26 (units: page width / 600).

## Space, shape, depth

- Spacing: 4, 6, 8, 12, 16, 20, 24. Gap between panels 12, window edge 12, panel padding 16.
- Radii: panel 16, popover and toast 14, search and segmented control 12, button 10, icon button and strip 9, square 8, tag 7, checkbox 5. Filter pills are fully round. Paper 3.
- Every panel has a 1 px `line` border. Icons are 20 px, or 16 px inside text buttons.

| Shadow | Light | Dark | Used by |
|---|---|---|---|
| sh0 | 0 1 2, 6% | none | panels |
| sh1 | 0 1 3, 18% | 0 1 3, 53% | selected tab, lit square |
| sh2 | 0 4 16, 14% | 0 4 16, 47% | paper, dragged row, zoom bar |
| sh3 | 0 12 36, 22% | 0 12 36, 67% | popover, toast, drawer |

Values are x, y, blur, opacity. Shadow colour is `#173028` in light and `#000000` in dark.

## Layout

Right to left. Title bar 52 high, then three zones that never change place between views:

| Zone | Width | Archive | Exam | Sheet |
|---|---|---|---|---|
| Right | 252 | filters | questions and tags | sheet settings |
| Centre | rest | table | page reader | A4 preview |
| Left, the dock | 288, or a 64 rail | the sheet being built | same | same, as the outline |

The dock is why adding never loses your place: the sheet is always in view and nothing navigates when you add.
Returning to the archive restores scroll, filters and focus.

- Minimum window 1024 x 700. Default 1440 x 900.
- Below 1280: the right zone becomes a drawer (268 wide, opened by the button at the start of the centre header), and the dock starts as a rail. In the sheet view the dock is always open, 280 wide.
- Above 1700 the centre takes the extra width; squares gain topic names.
- Window buttons sit at the far left, close outermost. If the toolkit cannot draw its own title bar well (snap layouts, resize edges, caption hit-testing), keep the system title bar and put this row under it.

## Archive table

Sizes: year column 72, sitting column 92, header 52, row 50 (one paper line). Group rows by year; a `line` rule between years, a `hair` rule between sittings.
The header, the year and the sitting stay in place while scrolling. The year label also sticks to the top of its own group.

**A column is a role, not a code.** A column is "units + which paper", for example `5 יח׳ · שאלון שני`. 35007, 35807, 35582 and 35572 are all that paper in different years, so they share one column and there are no empty stretches:

1. One paper in that sitting: it fills the column, and its squares show short topic names.
2. Two papers (a changeover year): side by side in equal halves when the column is at least 560 wide, otherwise stacked. Newer series first: 35582, 35572, 35807, 35007.
3. Each cell shows its own code, so nobody has to infer it. The second header line lists the codes in the rows now on screen, and changes as you scroll.
4. No paper in that sitting: a single dash.

Many columns (3, 4 and 5 units): columns are at least 240 wide (214 while filtering), always stacked, 32 per paper line, and scroll sideways under the fixed labels. While "only sittings with matches" is on, columns with no match are hidden and the header says how many. The units filter is remembered.

### Cell

In reading order: code (40), strip (fills), solution (26), open (26).

- **Square**: 32 high (28 stacked), number in 13 bold, `line` divider. Topic name appears from 600 cell width.
- **Hover** 350 ms or click: the peek card (312 wide) with a cut of the question, tags, solution link, "identical to" note, `הוספה לדף` and `פתיחה במבחן`. It flips above when there is no room. Plain click never adds.
- **Match**: `mark` fill, 4 taller, 1.9 times wider, with a dark 24 px plus button. **The plus adds at once.** The rest of the square opens the peek card. Stacked cells: 42 wide with a 20 px plus, and the solution and open buttons are hidden (the code still opens the exam).
- **On the sheet**: `accent` fill. A match on the sheet keeps a yellow inner outline and shows a check.
- **Not a match** while filtering: number drops to 400 `ink3`. Still usable.
- **Identical question** in the other paper of the sitting: `=` on a match. If one is on the sheet, both show as on the sheet.
- **Doubtful tag**: 7 px blue ring at the top left of the square.
- **Official solution**: icon button, opens the exam view on its solution. **None**: a 7 px dash in the same slot, tooltip `אין פתרון רשמי`, explained once in the legend. The slot keeps its width so the strips line up.
- **Not downloaded**: the open icon becomes a download icon. While downloading, a 3 px bar under the cell. The square, tags and filter work before the PDF arrives.

### Filters

Order: units, years (histogram of exams per year, bars turn yellow where there are matches), content, topic, sitting, paper, more (official solution, doubtful tags).
Content tags combine with AND; topics, sittings and papers combine with OR; groups combine with AND. Each count ignores its own group, except content, which also ignores the other chosen contents. Zero-count rows go `ink3` and stay clickable.
Active filters appear as removable marker pills in the centre header, next to `13 שאלות ב־11 מבחנים`.
Use short topic names in the squares: אנליטית, וקטורים, מרוכבים, גדילה, מעריכית, לוגריתמית, חזקה.

## Exam view

Pages lie on a squared desk (24 px grid, `grid` on `desk`). Each question has its button in the margin on the dock side, level with the question's top. Matching questions get a 5 px marker bar on the reading side. The selected one gets a 2 px green outline.
Arrows step through the current filter results, not through all exams, and the header says `1 מתוך 11`.
A switch in the header flips between `שאלון` and `פתרון רשמי`, keeping the selected question. With no solution the switch is replaced by the quiet text `אין פתרון רשמי`, never by a disabled button.

Tag editing: tags in the right panel each have a remove button, `+ תגית` opens a field with suggestions from the taxonomy only. Enter takes the first. A doubtful question shows a blue note with the reason and `התיוג נכון`. Edits save at once.

## Sheet view

- Titles are edited on the page itself or in the dock. Both update together. Hover shows a thin outline; focus a 2 px `accent` one.
- Drag by the grip. The numbers stay in place while the questions move, so a deliberate gap (1, 3, 4, 5) survives. A question dropped into another chapter joins it.
- A new question goes to the end of its chapter with the next number, and later numbers shift only when they would collide. `מספור מחדש לפי הסדר` resets to 1, 2, 3.
- The instruction line follows the numbers and the "how many to answer" stepper. Numbers that do not form a range are listed one by one.

## Component states

| Component | Rest | Hover | Pressed | Selected | Disabled |
|---|---|---|---|---|---|
| Primary button | `accent`, text `on` | `accent2` | scale 0.98 | | 55% opacity |
| Button | `surface`, `line2` border | `hover` | scale 0.98 | `soft`, `accentink`, check | 55% opacity |
| Icon button | no fill, `ink2` | `hover`, `ink` | `soft` | `soft`, `accentink` | hidden instead |
| Segment, tab | `ink2` on `well` | `ink` | | `surface`, bold, sh1 | 55% opacity |
| Filter pill | `line2` border | `hover` | | `mark`, `onmark` | |
| Checkbox row | `ctl` box | row `hover` | | `accent` box, check | |
| Input | `line2` border | `ctl` | | focus: `accent` border, 3 px `soft` halo | |
| Dock row | none | `hover`, remove button appears | sh2 while dragged | `hover` | |

Keyboard focus: a 2 px `pen` ring with a 2 px gap in the surface colour. Only for keyboard focus, not after a click. Text fields use their own halo instead.

Toast: 380 x 48, bottom centre, 62 above the window edge. `שאלה 2, קיץ 2010: נוספה לדף` with `ביטול`. Four seconds, paused on hover. One at a time; a new one replaces it.
Downloads: progress and a stop link at the end of the table footer, never a blocking dialog.
Empty states: no matches (says which filters clash, with a clear button), empty dock, empty sheet view.

## Motion

Curve `cubic-bezier(0.2, 0.8, 0.2, 1)` unless noted. Animate position, size and opacity only.

| What | ms |
|---|---|
| Hover fill, button press | 90, linear |
| Switch, tab fill | 140 |
| Peek card: fade and 6 px rise | 140 |
| Marker sweep over matches, from the right | 260 |
| Square widening | 220 |
| View change: fade and 6 px rise | 180 |
| Drawer: 24 px slide and fade | 200 |
| Question flies from its square to the dock | 300 |
| Dock row arrives | 240 |
| Rows making way while dragging | 160 |
| Toast in | 200 |

- Request frames only while something is moving. At rest there are **zero** timers and zero redraws: no pulsing, no spinner loops, no shimmer. The caret blink is the only exception.
- Download bars redraw when the value changes, at most 4 times a second.
- Only rows on screen animate. Scrolling cancels the sweep and closes the peek card.
- Reduced motion (Windows "Animation effects" off, `SPI_GETCLIENTAREAANIMATION`): every duration is 0 and nothing flies. The toast still appears.

## Hebrew and numbers

- Isolate each number, code, year and percentage left to right (U+2066 … U+2069) inside Hebrew text.
- `33⅓` **must** be isolated: `⅓` is a neutral character and otherwise jumps to the wrong side of 33. The same goes for ranges such as `1–5` and `2004–2026`.
- `ב־` and `ל־` use the maqaf (U+05BE), `יח׳` the geresh (U+05F3).
- Time runs right to left: 2004 is at the right of the year slider. "Back" points right, "next exam" points left.
- Singular forms are words: `שאלה אחת`, `עמוד אחד`, not `1 שאלות`.

## Keyboard

| Keys | Action |
|---|---|
| Ctrl+K or Ctrl+F | search |
| Arrows | move between squares and rows; left goes to the next question |
| Enter | peek; again to open in the exam |
| + or Space | add the focused question, or remove it if it is on the sheet |
| N / Shift+N | next / previous match |
| S | switch between exam and official solution |
| Alt+Left / Alt+Right | next / previous exam in the results |
| Esc | close popover or drawer, then clear search, then back to the archive |
| Ctrl+1 / Ctrl+2 | archive / sheet |
| Alt+Up / Alt+Down | move the selected question on the sheet |
| Delete | remove from the sheet |
| Ctrl+Z / Ctrl+Y | undo / redo |
| Ctrl+E / Ctrl+P | export PDF / print |
| Ctrl+B | open or collapse the dock |
| Ctrl + plus / minus / 0 | page zoom |

The mockup implements Ctrl+K, Enter, plus and Esc only. Match shortcuts on physical keys, so they work in the Hebrew layout.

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
- **Marker sweep**: a clip rectangle growing from the right edge, not a scaled texture.
- **Soft shadows**: pre-render each of the three as a nine-slice per theme and scale factor, rather than blurring every frame.
- **Flying question**: needs a layer above all panels.
- **Tabular digits**: if the toolkit cannot enable `tnum`, centre numbers in fixed-width boxes.
