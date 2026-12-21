# Terminal rendering code review

2026-12-21 · Reviewed the working tree based on `0b93429fd`.

**Defer both the CoreText bypass and full per-row layout caching.** Keep
the linear background and block merging changes and the smaller
`ShapedLine`. Measure the current build, then try two small GPUI changes
independently. If long-running TUIs still use too much CPU, try replaying
painted rows first.

The [terminal rendering study](research/terminal_rendering.md) measured
the build before those fixes. Dense coloured output was the only workload
over the 8.3 ms budget at 120 Hz. The estimated improvement from 36 ms to
8 ms still needs a measurement.

## Two findings in the current changes

1. **A split synchronized-update opener still requests a redraw.**
   [Processor::advance](../crates/vte/src/ansi.rs#L267) recognizes the
   opener only when the consumed slice equals the full `ESC[?2026h`.
   All 68 VTE unit tests passed. A separate probe split the eight-byte
   opener at each of its seven internal boundaries. Both calls returned
   `true` at every split, although the text stayed buffered until
   `ESC[?2026l`. The event loop can coalesce wakeups, so this does not
   establish how many extra frames were drawn. Add a regression test for
   all splits and preserve wakeups for visible output preceding the opener.
2. **Draw and present are timed separately.**
   [FrameStats](../crates/gpui/src/frame_stats.rs#L55) records the whole
   draw, its build and paint phases, and a separate present duration.
   Correct the study's table heading before assessing headroom. For a
   combined p95, time matched frames directly. Adding separate percentiles
   cannot give that result.

## Two smaller changes to measure first

### Cache macOS font metrics by FontId

On a layout cache miss, [layout_line](../crates/gpui_macos/src/text_system.rs#L442)
calls [font::metrics](../crates/gpui_macos/src/font.rs#L119) for each font
run. That measures `m` and `0`, glyph bounds, advances and underline
properties. Layout uses only ascent, descent and units per em.

Cache the base font metrics alongside `has_color_glyphs` for both loaded
and fallback fonts. Keep the existing scaling by font size. Compare layout
metrics across sizes, weights and fallback runs. This could reduce shaping
cost for both terminal and editor text.

### Preserve empty glyph bounds

The [macOS raster path](../crates/gpui_macos/src/text_system.rs#L303)
adds a pixel of padding on every side. A zero-by-zero rectangle becomes
two by two, bypassing [GPUI's empty-glyph check](../crates/gpui/src/window/paint.rs#L529).
Return empty bounds before padding when a glyph has no ink.

Keep spaces in shaped runs so positioning, underlines, selection and
automation retain the same text. Verify that spaces produce no sprites
and that marks, emoji and visible glyphs still render correctly. Compare
sprite counts and paint time on a padded table and a dense text screen.

## If sustained TUI CPU matters

Start with the [editor's paint replay pattern](../crates/editor/src/element/line_cache.rs#L226).
Keep [layout_grid](../crates/terminal_view/src/terminal_element.rs#L367)
and the cell snapshot unchanged. Compare each row's text, column positions
and resolved styles with the previous visible screen. Reuse the text
recording when geometry and font settings still match. Let
[Window::replay_paint](../crates/gpui/src/window/paint.rs#L150) reject
unsafe moves and repaint on a miss. Keep backgrounds, selection, block
elements, IME and cursor outside the recording.

Glyph painting accounted for 29–33% of draw time in the Vim and k9s
profiles. Replay can also skip layout cache lookups for unchanged runs.
It still costs time to compare rows, copy primitives and record changed
rows. Measure sparse updates, one-line scrolls and full redraws before
adding incremental grid layout.

## When to reconsider bypassing CoreText

The study attributed 30% of streaming draw time and 40% of an htop-style
redraw to CoreText. The quoted 0.6–1.0 ms is a rough ceiling on savings.
The replacement still has to select and position glyphs.

Font coverage alone cannot guarantee equivalent output.
[disable_ligatures](../crates/gpui/src/text_system/font_features.rs#L18)
only disables `calt`, and [forced-width layout](../crates/gpui/src/text_system/line_layout.rs#L610)
keeps shaped positions within one pixel of the grid. If new text remains
the bottleneck, limit an initial experiment to printable ASCII in validated
font configurations. Compare glyph IDs, positions and widths against
CoreText. Keep the existing path for everything else.

## Verification

The parser checks ran on Linux. The rendering proposals still need macOS
release measurements. Repeat the study at both grid sizes, tracking draw
and present separately, frames per update, instructions per frame and main
thread CPU. Include dense colours, synchronized page redraws, streaming
logs, htop, a spinner and Vim scrolling. Stop if the current build meets
the frame budget and sustained CPU is acceptable.
