# Bagrut DB: GUI toolkit decision

**Decision: Slint 1.19.1, winit backend, FemtoVG (OpenGL) renderer, with the software renderer compiled in as the fallback.**

Hebrew display, clicking and selection are right out of the box. Arrow keys, Home/End and paragraph direction are wrong
out of the box; about 60 lines in our own text field fix them (written and tested in `spikes/slint`). It gives rounded,
shadowed, animated UI at the monitor's 164 Hz, goes back to about zero CPU at idle, and is declarative, so
polish is cheap to build. Direct2D uses less memory and CPU but every widget, focus rule, animation and
accessibility node would be ours to write.

## Measurements

2026-12-24, Windows 11, RTX 4070, 164 Hz, 100% scaling, release builds, window 1280x800 unless noted. One 1200x1700 page bitmap.
Memory is private working set / commit in MB, child processes included. CPU is percent of ONE core.

| | Slint FemtoVG | Slint software | Slint Skia | Win32 + D2D | WebView2 (wry 0.58.2) |
|---|---|---|---|---|---|
| Exe, MB | 10.7 (same exe) | 10.7 | 17.2 | 0.16 | 0.54 + installed runtime |
| Start to first frame, ms | 355-389 | 80-83 | 613-713 * | 307-313 | 709 * |
| Idle memory | 71 / 133 | 15 / 16 | 96 / 221 | 26 / 82 | 72 / 182 (7 processes) |
| CPU time in 30 s idle, ms | 141 | 0 | 31 | 0 | 141 |
| Same, after animations ended, ms | 16 | 0 | 16 | not built | not measured |
| Table scroll, CPU % | 78 | 94 | 52 | 26 ** | not built |
| Table scroll, 2560x1400 window | 118 | 99 (saturated) | 90 | 45 ** | not built |
| ... with cached rows | **48** | not supported | 44 | - | - |
| Memory with 10 page bitmaps, scrolling | 144 / 229 | 85 / 86 | 172 / 297 | - | - |

\* Few runs. ** Not like for like: D2D redraws once per wheel message (about 30/s); Slint animates the scroll at 164 Hz.

- Table: 60 sittings x 10 papers x 3 chips, shadowed cards, sticky header. FemtoVG frame gap while scrolling at 2560x1400:
  median 6.3 ms, p95 7.2 ms; with cached rows 6.2 / 8.9 ms. So it holds 164 Hz.
- A 180 ms eased panel slide: median 6.3 ms, p95 6.6 ms between steps of the animated value (FemtoVG).
- Other jobs were using the CPU for part of the session. The start times (except *) and the table scroll rows were taken when it was
  mostly quiet; idle numbers were taken under load. While the machine was saturated, FemtoVG starts took 1-14 s.
- Exe sizes are with fat LTO. Thin LTO gives 11.8 MB.

## What was tried

| Candidate | Result |
|---|---|
| Slint 1.19.1 | Built with three renderers. **Chosen.** |
| Win32 + Direct2D/DirectWrite (`windows` 0.101) | Built: panels, list, page, table, native `EDIT` field. Leanest. Text display matches Slint's. Editing in the `EDIT` was not driven. Rejected on build and upkeep cost: a child `EDIT` also cannot take part in rounded, animated, layered UI. |
| WebView2 (wry) | Built as the baseline. Same memory as Slint FemtoVG, but 7 processes and a runtime dependency. |
| iced 0.14 | Small build. Displays the strings correctly. Rejected from source: `text_input` finds the caret by walking glyphs in visual order and draws a selection as one rectangle, so mixed text goes wrong. The caret could not be captured in a screenshot, so this is a code reading, not an observation. |
| GPUI 0.3 | Not built. No ready text field, and its line layout source calls its RTL handling a workaround. |
| egui 0.38.1 | Not built. No bidi code in `egui` or `epaint`. |
| windows-reactor 0.101 (WinUI 3) | Not built. Preview API, `FlowDirection` not exposed, needs the Windows App Runtime. |

## Hebrew editing in Slint

Checked with a scripted session through Slint's event API, plus mouse and key messages posted to the window
(Hebrew and English layouts), with screenshots. Images: `spikes/screenshots/`.

Right as shipped: bidi order, click-to-caret, split selection over mixed runs, typing in both layouts, backspace, delete.

Wrong as shipped, fixed in `HebrewField` (`spikes/slint/ui/app.slint`) and `move_caret` (`src/main.rs`):

1. **Left/Right are reversed and Home/End swapped** in RTL text. `key-pressed` intercepts them, computes the new offset in
   Rust and calls `set-selection-offsets`. Shift extends; Ctrl moves by word (Ctrl was written but not tested).
2. **Typing Latin first flips the whole line to left-to-right**, because direction comes from the first strong letter and there is no
   property for it. The field keeps an invisible RLM (U+200F) in front and strips it from the value it exposes.

Use this component for EVERY text field, never `LineEdit`. Remaining gaps:

- `move_caret` steps by `char`, not grapheme. Fine for unpointed Hebrew; use `unicode-segmentation` if niqqud matters.
- Setting `text` from code when the mark is re-added may disturb undo; Ctrl+C after Ctrl+A copies the RLM too. Neither was tested.
- The RLM is visible to UI Automation as one extra character in the value.
- After typing a digit at the end of a line the caret sits at the digit's right edge until the next letter. Cosmetic.
- Not tested: IME composition, physical keyboard with Shift/Ctrl, a second monitor with another DPI, a screen reader.

`33⅓` shows as `⅓33` in RTL text in Slint, DirectWrite and iced alike: this is the standard bidi rule. For
display wrap it as `\u{2066}33⅓\u{2069}` (LRI...PDI; not tried here). The PDF exporter should draw its own stacked fraction.

## Notes for the app builder

**Dependencies**

```toml
slint = { version = "1.19.1", default-features = false, features = ["std", "compat-1-2", "backend-winit",
          "renderer-femtovg", "renderer-software", "accessibility"] }
slint-build = "1.19.1"   # build-dependencies
```

- `SLINT_BACKEND=winit-femtovg | winit-software` picks the renderer. The backend has code to fall back when a renderer fails to start; that
  path was not exercised. Offer a software-renderer setting for machines with bad OpenGL drivers.
- Release profile: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `strip = true`. Fat LTO saves 1 MB and
  took over 5 minutes on the busy machine. Keep `.slint` in its own crate so that logic changes rebuild fast.
- `#![windows_subsystem = "windows"]` hides the console. Window icon: `icon: @image-url(...)` on `Window`. The exe icon needs a resource
  step such as the `winresource` crate (not tried).

**Licence.** GPLv3, paid, or royalty-free 2.0. Royalty-free covers desktop apps, open or closed, on condition of attribution: the `AboutSlint` widget
in an About screen reachable from the top-level menu, or the Slint badge on the public download page. Plan an About screen.

**RTL.** There is no layout mirroring. Children of `HorizontalLayout` run left to right, so list them in reverse (panel last = right side), set
`horizontal-alignment: right` on text, and compute table column x from the right edge.

**Main table.** `ListView` creates only visible rows; put the sticky header outside it. Set `cache-rendering-hint: true` on each row: it cuts scroll
CPU by more than half with FemtoVG. The software renderer ignores it and cannot keep up with this table, so drop shadows there.

**Animation.** `animate x { duration: 180ms; easing: cubic-bezier(0.2, 0, 0, 1); }`. List reordering has no built-in transition: position the items by
`y` and animate `y`. Avoid endless animations; they keep the renderer running.

**Page bitmaps.** Render on a worker thread into `SharedPixelBuffer` (it is `Send`; `Image` is not), then `weak.upgrade_in_event_loop` and
`Image::from_rgba8`. Render at the exact physical size shown (logical size x `window().scale_factor()`) and re-render after a resize or zoom. A 1200x1700 RGBA page is
8 MB; keep a small LRU of visible pages plus neighbours.

**Theming.** One `global Theme` with `in-out property <bool> dark` and derived colours; everything rebinds when it flips.

**Accessibility.** With the `accessibility` feature, UI Automation sees the field as `Edit` with its Hebrew name, and the rows as `Text`. Set
`accessible-role` and `accessible-label` on custom widgets.

**Automated tests**

- Input: `window().dispatch_event(WindowEvent::KeyPressed { text })` drives the real text field without focus (`selftest` in `main.rs`).
- Screenshots: `python spikes/measure.py EXE --shot out.png` uses `PrintWindow` with flag 3, works while covered, and can post
  clicks, drags, wheel and keys to the window it started. Posted keys cannot carry Shift or Ctrl. A software-renderer shot taken mid-scroll can
  show a torn frame; use `--settle 1`. `window().take_snapshot()` exists in the API (not tried).
- Build spikes with `CARGO_TARGET_DIR` outside the repo.
