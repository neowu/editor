# Benchmarks

Benchmarks drive the running app through `edctl perf-reset` / `perf`
(`automation.md`) and compare release builds on a scripted workload.

## Terminal rendering

`test/terminal_bench.py --edctl <path>` is the benchmark for terminal
rendering. It launches a fresh `ed` (the one next to that `edctl`), runs each
workload inside its terminal and prints one row per workload from `perf`.

- Keep it short: 3 s per workload after a 3 s warm-up, one run per build,
  about a minute in all. On current hardware a run repeats within 1% in
  instructions per frame and about 5% in mean draw time, and gives the same
  picture as runs of 10 s and more. Run longer only to chase a difference
  inside that noise.
- Workloads: `tfapply` (streamed plan output), `htop` (full redraw with new
  numbers), `vimscroll` (one-line scroll), `vimpage` (half-page repaint in a
  synchronized update) and `vimpage-nosync`, `spinner` (one cell changes),
  `dense` (every cell its own foreground and background), `idle` (no output:
  the frames the window draws anyway). Text is seeded, so two builds draw the
  same screens. A new rendering concern gets a workload here.
- Read instructions per frame first, then mean draw (with its build and paint
  phases). Present is timed apart from draw: a frame costs draw + present.
  Frames against updates shows redundant draws. Mean times rise at low update
  rates because the CPU idles between frames; instructions do not.
- The warm-up is there because the window draws a burst of cheap frames 1-3 s
  after a command starts, which would dilute the means.
- To compare with a commit, build it from a `git worktree` with
  `CARGO_TARGET_DIR` set to the main `target` (dependencies are reused), copy
  `ed` and `edctl` aside as a pair, then rebuild the working tree. A release
  binary left in `target` from earlier may not match either side.
- The window is 1728x1080 (a 187x50 grid) and must stay visible and
  uncovered. Do not build or run tests while it measures.
- Results and what they led to go to `memo/research/terminal_rendering.md`.
