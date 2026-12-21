# Terminal rendering research

Current state first (2026-12-21, after the fixes), then the 2026-11-24 study
of shaping and run granularity it builds on.

# Baseline 2026-12-21

Release build of the working tree on `0b93429fd` plus the fixes listed under
"What changed". Apple M5 Max, macOS 27.3, built-in display at 120 Hz (8.3 ms
per frame). Terminal mode, one tab, empty project, window 1728x1080, grid
187x50. Measured with `test/terminal_bench.py` (`spec/benchmark.md`): 3 s per workload, one run.

Short version:

- Every workload draws inside the frame budget except `dense`, which sits on
  it: 7.9 ms draw + 0.2 ms present, p95 8.5 ms.
- A normal frame draws in 1.9-3.4 ms and 10-18 M instructions, plus about
  0.5 ms present, whatever changed.
- The window draws one frame per update: no redundant frames are left in
  these workloads.
- Throughput is not a limit (about 140 MB/s, set by the writer).
- What is left is `dense` paint (6.7 ms for 9,350 one-cell runs), shaping
  new text, and redoing unchanged rows every frame.

## Frame cost

Mean ms. Draw is the whole draw; build and paint are phases inside it.
Present is timed separately, so a frame costs draw + present. p95 is of draw.

| Workload | Updates | Frames | Draw (build, paint), present | p95 | Lines shaped | M instr/frame | Main thread |
|---|---|---|---|---|---|---|---|
| tfapply, 33/s | 73 | 123 | 1.94 (0.67, 1.03), 0.43 | 3.25 | 2,899 | 12.3 | 11% |
| htop, 10/s | 30 | 33 | 3.39 (0.96, 1.97), 0.65 | 4.11 | 1,308 | 18.2 | 5% |
| vimscroll, 60/s | 180 | 182 | 2.00 (0.77, 0.94), 0.45 | 2.48 | 675 | 10.1 | 18% |
| vimpage, 30/s, synchronized | 90 | 92 | 2.99 (0.75, 1.90), 0.46 | 3.65 | 5,090 | 15.1 | 12% |
| vimpage-nosync, 30/s | 91 | 94 | 2.95 (0.75, 1.86), 0.47 | 3.66 | 4,702 | 14.7 | 12% |
| spinner, 12/s | 36 | 38 | 1.99 (0.83, 0.86), 0.62 | 2.26 | 4 | 9.7 | 4% |
| dense, 30/s | 90 | 164 | 7.93 (0.51, 6.73), 0.24 | 8.54 | 27 | 168.1 | 47% |
| idle | 0 | 4 | 0.70 (0.52, 0.12), 0.62 | 0.82 | 0 | 3.1 | 0.3% |

- The cost barely depends on how much changed: one spinner cell costs as
  much as a scrolled screen. Every frame copies all cells, rebuilds all runs
  and paints all glyphs.
- Low update rates look dearer in ms (htop, spinner) because the CPU idles
  between frames; compare instructions.
- `tfapply` and `dense` draw more frames than updates because one update
  arrives over several pty reads. `dense` writes 380 KB per update.
- A burst of about 54 cheap frames (0.56 ms each) is drawn 1-3 s after a
  command starts and nothing after it. The benchmark warms up past it. Not
  looked into.

## What changed since `0b93429fd`

Same script, both builds made the same way, one 3 s run each. Two more
rounds with a shorter warm-up repeated within 1% in instructions per frame.

| Workload | Before | After |
|---|---|---|
| dense, draw | 38.1 ms (build 30.9) | 7.9 ms (build 0.5) |
| dense, instructions per frame | 1,202 M | 168 M |
| dense, frames shown in 3 s | 71 | 164 |
| dense, main thread | 89% | 47% |
| vimpage synchronized, frames for 90 updates | 112 | 92 |
| vimpage synchronized, main thread | 14.4% | 12.4% |
| htop, draw (paint) | 3.59 (2.18) ms | 3.39 (1.97) ms |
| htop, instructions per frame | 18.8 M | 18.2 M |
| vimscroll / spinner / tfapply, instructions per frame | 10.2 / 9.8 / 12.2 M | 10.1 / 9.7 / 12.3 M |

- **Background merge.** `merge_background_regions` was quadratic and, for
  cell backgrounds, did nothing a per-line region does not already do. Cell
  backgrounds now become rects directly; block elements merge in one pass
  (`merge_regions_vertically`). The estimate was 36 ms to 8 ms; measured
  38.1 to 7.9.
- **Synchronized updates.** The pty reader woke the window for a read that
  only opened an update (`CSI ? 2026 h`), so an update spanning several
  reads drew twice. `Processor::advance` now reports whether anything
  changed, also when the opener is split across reads. With a screen whose
  updates are larger (every word its own colour) the same workload went
  from 148 to 91 frames for 90 updates.
- **Small items.** `ShapedLine` keeps one `DecorationRun` inline instead of
  32, a run's text no longer reserves 100 bytes, and the timing code in
  `layout_grid` and `paint` is gone. Together about 3% fewer instructions
  on htop and nothing measurable elsewhere; the profile's 5-8% `memmove`
  share did not turn into that much. The cost is one allocation when an
  editor line with more than one decoration run is shaped; not measured in
  the editor.

The short benchmark gives the same picture as the earlier runs of 5-10 s
per workload on `0b93429fd`: tfapply 1.90 then, 1.95 now on the same commit;
htop 3.24 / 3.59; vimscroll 1.74 / 2.11; vimpage 2.51 / 2.62; spinner
2.05 / 2.01; dense 35.7 / 38.1.

## Empty glyphs and stored metrics

After `1b7a8ee07`: a glyph without ink keeps empty raster bounds (no sprite
for a space), and font metrics are measured once per font instead of per
font run on every layout miss. Both changes together, not measured apart.
M instructions per frame, two runs of the new build against three of the
old one:

| Workload | Before | After | |
|---|---|---|---|
| htop | 18.0-18.6 | 17.0-17.4 | -5% |
| vimpage-nosync | 15.0-15.1 | 14.3-14.4 | -5% |
| tfapply | 12.4-12.6 | 12.1 | -3% |
| vimscroll | 10.4-10.5 | 10.2 | -2% |
| spinner | 9.9 | 9.8 | noise |
| dense | 178-181 | 178-179 | noise |
| idle | 3.0-3.1 | 3.1 | same |

- Mean draw moved the same way (htop 3.3-3.4 to 3.2 ms, vimpage-nosync
  2.9-3.15 to 2.8 ms) but inside its 5% noise elsewhere.
- `dense` has no spaces and almost no layout misses, so it does not move.
- Not comparable in these runs: `vimpage` (synchronized) drew 129-171 frames
  for 90 updates in both builds, against 92 in the baseline above, so its
  per-frame numbers are diluted by a varying number of extra frames. One old
  run of `tfapply` drew 75 frames instead of about 120 and `htop` 49
  instead of about 33. The frame count per update is not stable; not looked
  into.

## Where a frame goes

`sample` on the main thread of `0b93429fd`, share of `Window::draw`, from
the earlier long runs (600-1,600 samples per workload; small rows are
rough). Not repeated after the fixes, which changed `dense` and little else.

| | vimscroll | vimtype | k9s | htop | tfapply |
|---|---|---|---|---|---|
| `TerminalElement::paint` | 47% | 49% | 38% | 72% | 53% |
| - `paint_line` (glyph sprites, scene, bounds tree) | 30% | 33% | 29% | 22% | 17% |
| - `shape_line` | 14% | 12% | 7% | 48% | 33% |
| - - of which CoreText (cache misses) | 4% | 3% | 5% | 40% | 30% |
| `TerminalElement::prepaint` (`layout_grid`) | 22% | 19% | 16% | 9% | 7% |
| - of which `Terminal::sync` (cell copy) | 5% | 3% | 3% | 2% | 1% |
| Present (`MacWindow::draw`) | 8% | 8% | 27% | 6% | 15% |
| Rest of the window (layout, tab bar, views) | ~15% | ~15% | ~15% | ~10% | ~15% |

Throughput, same build and runs: 138-153 MB/s for 89-235 MB floods while
the window kept drawing at 117-126 frames/s. The rate is the writer's: the
pty reader spent 37% of its time waiting for bytes.

## Open

Ordered by what to try first. `memo/code_review.md` argues the first two
and the order of the rest.

1. **Empty glyph bounds.** Done, see "Empty glyphs and stored metrics".
2. **Font metrics per `FontId`.** Done, same section.
3. **`dense` paint.** 6.7 ms for one run per cell: one `shape_line` call,
   one `SharedString` and one background rect each. It is the only workload
   at the budget. Not profiled since the fix.
4. **Unchanged rows.** Copying cells, building runs and painting glyphs for
   rows that did not change is 60-70% of a TUI frame. Replaying a row's
   recorded paint, as the editor does (`3641f2026`), is the smaller step;
   caching row layout too is the larger. Only this lowers the 2 ms floor.
   Not needed for the budget; it would cut CPU for TUIs that update all day.
5. **Shaping new text.** 30% of a streaming frame and 40% of an htop-style
   redraw, 0.6-1.0 ms at most. The fast path at the end of this file is a
   second glyph path that has to match CoreText: same glyph ids under the
   font's default features (only `calt` is off), the rule in
   `apply_force_width_to_layout` that a glyph within 1 px keeps its shaped
   x, and no combining or joining characters. Deferred.

Left alone: the `SharedString` built per run each frame (avoiding it needs
a new gpui paint entry point, for one allocation per run over 23 bytes) and
the cursor character shaped every frame (a cache hit).

Not a problem: pty throughput, run granularity, present time. Not measured:
scrolling back through history, selection, search, resize, the smaller
152x41 grid after the fixes.

# Shaping and run granularity (2026-11-24)

Evaluated 2026-11-24 (macOS only, release build).

Question: the terminal uses a fixed-width font on a cell grid, so can text
shaping be skipped, and did keeping spaces inside text runs (d5020f798c) cost
performance?

Answer: whole-line runs are a net win; keep them. Skipping shaping would save
at most ~0.5 ms per frame while output streams and nothing otherwise, so it is
not worth a second code path today.

## How it renders

- `alacritty_terminal` is only the emulator core: pty, escape parser, cell
  grid. Alacritty's renderer (OpenGL, own glyph cache) lives in its
  application crate and cannot paint inside a GPUI element.
- `terminal_view/src/terminal_element.rs` adapts the grid to GPUI:
  `layout_grid` batches adjacent same-styled cells on a line into
  `BatchedTextRun`s, merges backgrounds into rects, and places cursor,
  selection and hyperlinks.
- Each run is painted with one `shape_line` call at
  `column * cell_width`; `force_width` snaps glyphs back onto the grid
  (`apply_force_width_to_layout`). Positions never depend on shaping.
- Shaping is there to pick glyphs, not widths:
  - system font fallback for characters the font lacks,
  - combining marks, zero-width joiners, variation selectors,
  - complex scripts.
  Ligatures are off in the terminal, so they are not a reason.
- Shaped lines are cached by run text + font + size: current frame, previous
  frame, then a 4096-entry LRU (`gpui/src/text_system/line_layout.rs`). A hit
  is one hash lookup.

## Run granularity

- Before d5020f798c blank cells were skipped, so runs broke at every space:
  one run, cache key and paint per word. This was a side effect, not a design.
- Now blanks between same-styled cells stay in the run when the run has no
  background, underline or strikethrough. A plain line is one run. `edctl wait
  --text` can match phrases because of it.

## Font coverage

Checked with `CTFontGetGlyphsForCharacters` on the installed
"JetBrainsMono Nerd Font":

| Characters | Has glyph |
|---|---|
| Latin, box drawing, Nerd icons | yes |
| CJK, kana, hangul | no |
| Emoji | no |

- CJK and emoji render today only through CoreText's automatic fallback
  during shaping. This is separate from the configurable fallback list
  (`Font.fallbacks`), which was always `None` and has been removed.
- A merged font such as JetBrainsLxgwNerdMono (not inspected) would cover
  common CJK, but not colour emoji (Apple Color Emoji) or rare characters.
- So dropping the shaper entirely always loses emoji and combining
  sequences, whichever font is used.

## Measurement

Workload: a script streams 20,000 lines into the terminal, 10 lines every
5 ms (~12 s, ~1,500 frames). Window 1400x900, empty project, measured with
`edctl perf-reset` / `perf`. One clean run per variant; per-word numbers
repeated within 1% over two rounds.

| Workload | Instructions per frame, per-word -> whole-line | Mean paint per frame | Lines shaped |
|---|---|---|---|
| Cargo-style build log (styled prefix, unique tail) | 10.0M -> 7.6M (-24%) | 1.30 -> 0.90 ms | 32,200 -> 16,000 |
| Test output (`test x ... ok`) | 6.9M -> 6.85M | 0.91 -> 0.91 ms | 16,000 -> 15,900 |
| Random prose, 12 words from a 1,500-word vocabulary | 6.8M -> 7.8M (+15%) | 0.92 -> 1.00 ms | 11,000 -> 18,000 |
| Same line repeated (all cache hits) | 5.3M -> 4.6M (-13%) | 0.52 -> 0.37 ms | ~0 |

- Random prose is the case built to favour per-word caching (repeated words
  across different lines); it costs under 0.1 ms per frame more.
- A whole frame draws in ~1.7-1.8 ms either way, against 8.3 ms at 120 Hz.
- Shaping new lines costs ~0.5-0.6 ms per frame over the static case, about
  50 us per new line. That is the ceiling for any no-shaping fast path.

Measuring notes:

- macOS throttles a covered window; runs with far fewer than ~1,500 frames
  were discarded.
- Right after `edctl launch`, `terminal_panel::ToggleShell` can be ignored;
  retry until `terminal-view` holds focus.
- Launch on an empty folder: `--fresh` on a real project still restores its
  open tabs.

## Option if it ever matters: fast path without visual trade-off

Per run:

1. If every character has a glyph in the font (cmap lookup, cacheable per
   char) and the run has no zero-width characters, emit glyph ids directly on
   the grid.
2. Otherwise shape as today.

- Renders identically with any font; a CJK-inclusive font only makes more
  runs take the fast path.
- Gains only on cache misses (streaming output). Cached lines are unchanged.
- Costs a second code path; the shaper path stays.
- Terminal only: the editor's buffer font has ligatures on and needs shaping.

Revisit if profiles of fast terminal output show shaping as a large share of
frame time, e.g. much larger grids or higher output rates than tested here.
