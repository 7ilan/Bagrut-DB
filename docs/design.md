# Bagrut DB: design spec

Interactive reference: `design/mockup.html` (open in a browser; URL options are listed at the top of the file).
Screenshots of every state: `design/screenshots/`. Where this file and the mockup disagree, this file wins.
The mockup and its screenshots have the flatter greens of versions 1.0 and 1.1.
The mockup uses the project's real exams, tags and solution coverage. Question pictures load from `data/cuts` when it
exists; without it, grey lines stand in. The 3 and 4 unit papers in `all=1` are invented, to test many columns.

## Idea

Graphite and emerald, with sand beside them: the palette is the user's own (2026-12-30), light and dark. Green title bar, a
quiet filter panel, a neutral background and cards on it. The levels keep blue, orange and plum, and a search match stays
marker yellow. `ink3` in light and the green text (`accentink`) are a little stronger than the user's table, for contrast and
for colour blind people.
Every accent colour has one job, everywhere:

| Colour | Means | Never used for |
|---|---|---|
| Green ink (`accent`) | things you do, what is selected, and "already in my test" | decoration |
| Blue pencil (`u5`) | 5 units | links, "information" |
| Orange pencil (`u4`) | 4 units | warnings |
| Plum pencil (`u3`) | 3 units | errors |
| Sand (`sand`) | tags of a question, the rule between years | buttons |
| Marker yellow (`mark`) | "this matches your filter" | warnings, buttons |
| Violet pen (`pen`) | "someone should check this" (doubtful tag), keyboard focus | links |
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
| `bg` | `#DCE6DB` | `#20352B` | window and tab bar |
| `side` | `#F0F2EB` | `#1D231F` | filters, side lists, opened parts of a box |
| `surface` | `#FFFFFF` | `#282D2A` | boxes, buttons, fields |
| `main` | `#FAF8F3` | `#141816` | the window behind them: headers, table, open tab |
| `sand` | `#DCD0BC` | `#D9C4A2` | tags of a question |
| `onsand` | `#24352C` | `#2B2416` | text on sand |
| `raised` | `#FFFFFF` | `#353C38` | dragged row |
| `well` | `#E1E8DF` | `#343B37` | segmented control |
| `hover` | `#EBF1EA` | `#333A36` | hover fill |
| `desk` | `#FAF8F3` | `#141816` | behind pages |
| `grid` | `#EAE7DC` | `#1F2622` | squares on the desk |
| `line` | `#D8DED5` | `#414B44` | dividing rules |
| `line2` | `#B3C0B4` | `#5C6A61` | button outlines |
| `hair` | `#E8ECE5` | `#313833` | reserve: very light rule |
| `u5` | `#065C97` | `#A3D3FB` | 5 units: heading, its rule |
| `u5soft` | `#D3E8FB` | `#204663` | exam button in the table |
| `u5line` | `#3D7FB8` | `#5B96C4` | its outline |
| `u4` | `#8C4802` | `#FEAE74` | 4 units |
| `u4soft` | `#FDE0CC` | `#593820` | exam button |
| `u4line` | `#B56B31` | `#C2814F` | its outline |
| `u3` | `#6B2456` | `#E08ABF` | 3 units |
| `u3soft` | `#FADCEE` | `#503046` | exam button |
| `u3line` | `#954F7E` | `#B8769F` | its outline |
| `yearline` | `#DCD0BC` | `#D9C4A2` | table: rule between years |
| `sittingline` | `#D8DED5` | `#414B44` | table: rule between the sittings of a year |
| `cellmark` | `#FFF2A6` | `#524815` | exam button with a match |
| `cellmarkline` | `#8E7005` | `#CDAE3A` | its outline |
| `ctl` | `#6A7C6F` | `#86958B` | checkbox outline, switch off, grips |
| `ink` | `#24352C` | `#EDF2EE` | text |
| `ink2` | `#46574C` | `#BAC6BE` | secondary text, icons |
| `ink3` | `#56675B` | `#9BAAA0` | counts, hints, no match |
| `accent` | `#16805B` | `#4ADE80` | primary buttons, hovered exam |
| `accent2` | `#0F6A4A` | `#7CEBA4` | primary hover |
| `accentink` | `#0A6A4F` | `#7AEDBB` | green text and links |
| `on` | `#FFFFFF` | `#0C2416` | text on accent |
| `soft` | `#CDE6D8` | `#1F4A33` | selected fill, input halo |
| `mark` | `#FFDE3B` | `#F6D34A` | search match |
| `onmark` | `#332A00` | `#2A2100` | text on a match |
| `markline` | `#DDB100` | `#D9B52E` | outline of a match |
| `bars` | `#86C0A4` | `#3F7355` | reserve: quiet green |
| `pen` | `#7049BC` | `#A78DF0` | doubtful, focus ring |
| `pensoft` | `#F0EEFD` | `#312C45` | doubtful note fill |
| `penline` | `#C9C1E8` | `#605584` | doubtful note border |
| `danger` | `#B3202F` | `#FB8C8E` | errors, close hover |
| `ondanger` | `#FFFFFF` | `#2B0A08` | text on danger |
| `skel` | `#D8DED5` | `#414B44` | placeholder lines |
| `tbg` | `#24352C` | `#EDF2EE` | toast fill |
| `tink` | `#FFFFFF` | `#282D2A` | toast text |
| `tact` | `#7ADDB4` | `#0F6A4A` | toast action |

Exam and sheet pages are white paper (`#FFFFFF`, ink `#16201C`) in both themes, because they show what will be printed.
`cell` and `cellline` are a green pair for a table without levels.

### Contrast and colour blindness

`python design/colours/check.py` reads `ui/theme.slint` and checks every pair that is used (text 4.5, control outlines 3), and that
colours with different meanings are told apart, also with protan, deutan and tritan vision. It must pass after every change
of a colour. The three levels differ in lightness as well as in hue, because blue and plum are close to a deutan eye.

| Pair | Light | Dark |
|---|---|---|
| `ink` on `surface` | 16.2 | 12.0 |
| `ink2` on `surface` | 8.2 | 8.7 |
| `ink2` on `bg` | 5.6 | 11.3 |
| `ink2` on `well` | 6.5 | 10.8 |
| `ink2` on `cellmark` | 7.2 | 5.6 |
| `ink3` on `surface` | 6.9 | 6.4 |
| `ink3` on `side` | 6.3 | 7.3 |
| `ink3` on `bg` | 4.7 | 8.3 |
| `ink3` on `hover` | 6.1 | 5.1 |
| `accentink` on `surface` | 6.6 | 10.0 |
| `accentink` on `side` | 6.1 | 11.3 |
| `accentink` on `soft` | 5.0 | 6.1 |
| `on` on `accent` | 6.6 | 8.9 |
| `on` on `accent2` | 9.6 | 11.0 |
| `onmark` on `mark` | 10.7 | 10.9 |
| `pen` on `surface` | 6.2 | 5.2 |
| `pen` on `pensoft` | 5.4 | 4.9 |
| `danger` on `surface` | 6.6 | 6.2 |
| `ondanger` on `danger` | 6.6 | 8.0 |
| `tact` on `tbg` | 9.9 | 5.6 |
| `u5` on `surface` | 7.0 | 8.9 |
| `u5` on `u5soft` | 5.6 | 6.3 |
| `u4` on `surface` | 6.9 | 7.8 |
| `u4` on `u4soft` | 5.5 | 5.7 |
| `u3` on `surface` | 10.4 | 5.8 |
| `u3` on `u3soft` | 8.2 | 4.6 |
| `ink` on `u5soft` | 12.9 | 8.4 |
| `ink2` on `u5soft` | 6.5 | 6.1 |
| `ink2` on `u4soft` | 6.5 | 6.4 |
| `ink2` on `u3soft` | 6.5 | 6.9 |
| `ctl` on `surface` | 4.2 | 4.7 |
| `ctl` on `hover` | 3.7 | 3.7 |
| `accent` on `bg` | 4.5 | 10.0 |
| `cellmarkline` on `surface` | 4.7 | 6.5 |
| `u5line` on `surface` | 4.3 | 4.5 |
| `u5line` on `hover` | 3.8 | 3.5 |
| `u4line` on `surface` | 4.1 | 4.4 |
| `u4line` on `hover` | 3.7 | 3.5 |
| `u3line` on `surface` | 5.7 | 4.1 |
| `u3line` on `hover` | 5.0 | 3.3 |

Never put `mark` on `accent`: in dark they are equally light. `line`, `line2`, `sittingline` and `hair` are decorative. State is never
shown by colour alone: a match says how many questions, an added question says `נוסף` with a check, a doubtful tag says so in words,
and a level stands in words over its papers.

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
| sh1 | 0 1 3, 18% | 0 1 3, 53% | question box, hovered exam cell, selected segment |
| sh2 | 0 4 16, 22% | the same | paper, dragged row |
| sh3 | 0 12 36, 22% | 0 12 36, 67% | toast |

Values are x, y, blur, opacity. Shadow colour is `#1C2430` in light and `#000000` in dark, and `#10151E` for sh2.
The main surface has a border and no shadow: the picture of it would be as large as the window.

## Window and tabs

Right to left. A 44 high bar with tabs and window buttons centred at 24, then one rounded surface with 12 around it. The active tab joins the surface: same fill, no line between them.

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
- Ctrl+wheel keeps the exam under the pointer in place. No animation: every size changes, so each step draws the full table again.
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
3. **Foot**: small text buttons. `הצגת הפתרון` or `הצגת התשובה` (when only final answers exist) opens the official solution inside the box. `עריכת תגיות`. A doubtful tag adds `תיוג לא ודאי, כדאי לבדוק` in violet at the far side. With no solution there is simply no button.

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
| Tab | exam: `well`; fixed: no fill | `ink` | | `surface`, bold, `line` border, 3 px `accent` along the top | |
| Segment | `ink2` on `well` | `ink` | | `surface`, `accentink`, bold, sh1 | 55% opacity |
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
| Opening: the logo draws itself, the name rises, the window's content follows | 2350 + 350 |
| Light to dark and back: a picture of the old look fades over the new one | 260 |

- **The colours change in one frame**, under a picture of the old look that fades (`Before`, `src/theme.rs`).
  `Theme.still` holds the hover animations meanwhile. Never animate a colour that comes straight from `Theme`
  with anything but `d-hover`.
- What makes a frame slow is making textures. So icons are lines (`design/icons/paths.py`), large shadows do not change with the
  theme, and each row of the table is kept as a picture (`cache-rendering-hint`), so that a hover or a scroll draws only what changed.
- The opening screen loads nothing; the look for updates runs behind it. A click or a key skips it. It does not come with reduced motion.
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
UI icons: `design/icons`, own drawings, 20 px grid, 1.6 stroke, `currentColor`. After a change run `python design/icons/paths.py`.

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
