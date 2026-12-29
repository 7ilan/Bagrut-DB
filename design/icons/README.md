# UI icons

Drawn for this project. 20x20 grid, 1.6 stroke, round caps and joins, `currentColor`.
Dots are zero-length strokes at width 2.2. `back` points right on purpose: in a right-to-left window, back is to the right.
The app draws them as lines. After adding or changing one, run `python design/icons/paths.py`, which writes `ui/components/icon-paths.slint`.
Use them as before: `Icon { source: @image-url("…/close.svg"); }`. One that is not in that file still works, but is slower to recolour.
