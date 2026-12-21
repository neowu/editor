# Terminal plan: vendor vte + alacritty_terminal, OSC 133, OSC 7501

Written 2026-12-19. Three pieces of work, in this order.

## Goals

1. Vendor `vte` and `alacritty_terminal` so the parser can be extended and optimized.
2. Red dot (and the close/quit confirmation) shows only when a command is actually
   running, including inside a nested shell (`container machine run`, ssh, containers).
3. Support OSC 7501 (Program Status Protocol) so agent harnesses (codex, claude code)
   can notify when they finish or block.

## Current state

- `crates/terminal/Cargo.toml` pins `alacritty_terminal` to upstream git rev
  `3eb15387a` (2026-12-11, bumped from `aa5d942`; uncommitted at the time of writing).
  `vte` is 0.15.0 from crates.io, the same version upstream alacritty uses.
- `crates/terminal/src/alacritty.rs` wraps alacritty: `ZedListener` forwards
  `alacritty_terminal::event::Event` as `TerminalBackendEvent` over `events_tx`;
  `spawn_event_loop` hands the PTY to alacritty's `EventLoop`, which owns the read loop.
- Red dot: `Terminal::has_running_process` (`terminal.rs`) ->
  `PtyProcessInfo::has_foreground_job` (`pty_info.rs`), which compares
  `tcgetpgrp` of the PTY with the shell pid. It cannot see inside a VM: the
  foreground process is `container` for the whole session.
- Unknown OSC numbers are dropped in vte `src/ansi.rs` (`osc_dispatch` -> `unhandled`).
  The `Handler` trait has no hook for them. vte 0.15.0 and vte master parse neither
  133 nor 7501 (master only adds OSC 7 `set_cwd`, which alacritty's `Term` ignores).
- Upstream `a55e4c8` moved `foreground_process_path` into `alacritty_terminal`;
  check whether it lets `pty_info.rs` shrink.

## Step 1: vendor

- Copy `vte` (0.15.0, or master for the partial-UTF-8 fix `80d9877`) and
  `alacritty_terminal` (at the pinned rev) into `crates/`, as workspace members.
- Point `alacritty_terminal` at the vendored `vte`; drop the direct crates.io `vte`
  dependency in `crates/terminal/Cargo.toml` in favour of the workspace one.
- Trim what is unused (Windows tty, serde feature if unused), make it pass
  `cargo lint`, format with `cargo +nightly fmt --all`.
- Record in `spec/upstream.md` which upstream revs the vendored copies came from,
  and update the alacritty note in `spec/platform.md`.
- No behaviour change in this step; `cargo test -p terminal` must still pass.

## Step 2: OSC 133 and the red dot

Protocol (FinalTerm semantic prompts): `OSC 133 ; A` prompt start, `B` prompt end,
`C` command started, `D ; <exit>` command finished. Marks travel in the byte stream,
so they work through VMs and ssh. Verified: fish 4.9.3 emits all four by default
(`133;A;click_events=1`, `133;B`, `133;C;cmdline_url=...`, `133;D;0`). bash/zsh need
an rc snippet. Not checked: which shell the container machines run.

Implementation:

- vte: add a `Handler` method for the prompt mark (A/B/C/D + optional exit status),
  dispatched from `osc_dispatch` on `b"133"`. Ignore extra parameters.
- alacritty_terminal: `Term` implements it and sends a new `Event` variant.
- `crates/terminal`: new `TerminalBackendEvent` variant; keep the last mark per
  terminal next to `PtyProcessInfo`.

Rule for `has_running_process` on a PTY terminal:

| Host foreground | Marks seen since this job started | Running |
|---|---|---|
| The shell | - | No |
| A job | None | Yes (today's behaviour) |
| A job | Last mark is A, B or D | No (nested shell at its prompt) |
| A job | Last mark is C | Yes |

- The host `tcgetpgrp` check stays the outer gate.
- Reset the stored mark whenever the host foreground process changes
  (`last_foreground_pid` / `process_changed` already track this). Otherwise a stale
  prompt mark from a VM session hides the dot for a later host command in a shell
  that emits no marks.
- The host shell's own `C` arrives before the job takes the foreground; make sure the
  reset does not discard a nested shell's first `A` (reset on foreground change, then
  apply marks that arrive after it). Cover the ordering with a unit test.
- Conservative failure: a nested shell without integration keeps the dot.
- The dot must refresh on a mark, not only on the existing wakeup recheck.

Tests: unit tests for the vte dispatch, the mark state machine and the table above;
an e2e/automation case per `spec/test.md` / `spec/automation.md` if practical.
Spec: update the "still runs a process" bullet in `spec/platform.md`.

## Step 3: OSC 7501

Read the original specification first. What follows comes from secondary write-ups
(spec 0.4, 2026-10-10) and is unverified:

- Form: `OSC 7501 ; key=value:key=value ST`, terminated by BEL or `ESC \`,
  at most 4096 bytes.
- `state=<idle|working|done|blocked|error|clear>` is required; a sequence with a
  missing or invalid state is dropped.
- Probe: the program sends `OSC 7501 ; ?` and a supporting terminal replies with the
  same query. The reply must be written before the reply to a following `CSI c`.

Implementation:

- vte: `Handler` method carrying the parsed state and remaining key/values, plus one
  for the probe.
- alacritty_terminal: `Term` answers the probe through the existing `PtyWrite` event
  (keeps order with the `CSI c` reply) and sends a program-status `Event`.
- `crates/terminal`: `TerminalBackendEvent::ProgramStatus`, stored per terminal and
  emitted as a `terminal::Event`.
- `crates/terminal_view`: handle it next to `Event::Bell` (`terminal_view.rs`):
  notify on `done` / `blocked` / `error` when the terminal is not focused, and show
  the state on the tab. Decide how it interacts with the red dot (`working` could
  count as running; `idle`/`done` as not).

Tests and spec as in step 2.

## Alternative if vendoring is dropped

`EventLoop<T: EventedPty, U>` is generic over the PTY. A wrapper around `tty::Pty`
whose reader feeds each chunk through a second raw `vte::Parser` (only `osc_dispatch`
for 133 and 7501) can send the same events over `events_tx` with no forks, at the
cost of scanning the bytes twice.

## Unrelated cleanup

`crates/terminal_view/scripts/` (`print256color.sh`, `truecolor.sh`) is referenced
nowhere and can be deleted.
