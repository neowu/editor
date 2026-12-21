#!/usr/bin/env python3
"""Short terminal rendering benchmark, see spec/benchmark.md.

    test/terminal_bench.py --edctl target/release/edctl [--seconds 3] [--only htop,dense] [--json out.json]

Launches a fresh `ed`, runs each workload in its terminal and prints one row per workload
from `edctl perf`. Each workload re-runs this file with `emit` inside the terminal.
"""

import argparse
import json
import os
import random
import subprocess
import sys
import tempfile
import time

ESC = "\x1b"
WINDOW = (1728, 1080)
SPINNER = "|/-\\"
# The window draws a burst of frames 1-3 s after a command starts (the tab's running mark);
# measuring starts after it so those frames do not dilute the means.
WARMUP = 3.0
# Updates per second. `vimpage` also runs without synchronized updates to compare frame counts.
WORKLOADS = {
    "tfapply": 33,
    "htop": 10,
    "vimscroll": 60,
    "vimpage": 30,
    "vimpage-nosync": 30,
    "spinner": 12,
    "dense": 30,
    # Control: no output, so its frames are the ones the window draws anyway.
    "idle": 1,
}
WORDS = (
    "resource aws_instance module data vpc subnet cluster node policy role bucket queue "
    "lambda timeout region enabled default private public gateway route table index key "
    "value string number tags name arn id count each for_each depends_on lifecycle"
).split()


def word_line(rng, cols):
    line = ""
    while len(line) < cols:
        line += rng.choice(WORDS) + (str(rng.randrange(10000)) if rng.random() < 0.3 else "") + " "
    return line[:cols]


def highlighted_line(rng, cols):
    """A line shaped like source code: indented, shorter than the grid, a few colour runs."""
    indent = 4 * rng.randrange(4)
    out, width, limit = [" " * indent], indent, min(cols - 12, rng.randrange(30, 110))
    while width < limit:
        words = " ".join(rng.choice(WORDS) for _ in range(rng.randrange(1, 4)))
        out.append(f"{ESC}[38;5;{rng.choice((39, 81, 114, 180, 204, 245))}m{words}{ESC}[0m ")
        width += len(words) + 1
    return "".join(out)


class Emitter:
    def __init__(self, name, seconds):
        self.name = name
        self.seconds = seconds
        self.rng = random.Random(name)
        size = os.get_terminal_size()
        self.cols, self.rows = size.columns, size.lines
        self.frame = 0

    def write(self, text):
        os.write(1, text.encode())

    def setup(self):
        if self.name == "tfapply":
            return
        self.write(f"{ESC}[?1049h{ESC}[?25l{ESC}[2J{ESC}[H")
        if self.name in ("vimscroll", "spinner") or self.name.startswith("vimpage"):
            self.write("".join(f"{ESC}[{row};1H{highlighted_line(self.rng, self.cols)}" for row in range(1, self.rows)))
        if self.name == "vimscroll":
            self.write(f"{ESC}[1;{self.rows - 1}r")

    def teardown(self):
        if self.name != "tfapply":
            self.write(f"{ESC}[r{ESC}[0m{ESC}[?25h{ESC}[?1049l")

    def update(self):
        rng, cols, rows = self.rng, self.cols, self.rows
        self.frame += 1
        if self.name == "tfapply":
            # Resource blocks for the first 60% of the run, then bold status lines.
            if self.frame * 0.03 < self.seconds * 0.6:
                lines = []
                for _ in range(rng.randrange(35, 200)):
                    sign, color = rng.choice((("+", 32), ("~", 33), ("-", 31)))
                    lines.append(f"  {ESC}[{color}m{sign}{ESC}[0m {word_line(rng, rng.randrange(30, 110))}")
                return "\r\n".join(lines) + "\r\n"
            if self.frame % 3:
                return ""
            return f"{ESC}[1maws_instance.node[{rng.randrange(900)}]: Still creating... [{self.frame}s elapsed]{ESC}[0m\r\n"
        if self.name == "htop":
            out = [f"{ESC}[H"]
            for cpu in range(8):
                used = rng.randrange(10, 60)
                out.append(f"{ESC}[36m{cpu:3}{ESC}[0m[{ESC}[32m{'|' * used}{ESC}[0m{' ' * (60 - used)}{used * 1.6:5.1f}%]\r\n")
            out.append(f"{ESC}[30;42m{'  PID USER      PRI  NI  VIRT   RES   SHR S CPU% MEM%   TIME+  Command':<{cols}}{ESC}[0m\r\n")
            for _ in range(rows - 10):
                row = (
                    f"{rng.randrange(99999):5} neo        20   0 {rng.randrange(9999):5}M {rng.randrange(999):4}M "
                    f"{rng.randrange(99):4}M S {rng.random() * 99:4.1f} {rng.random() * 9:4.1f} "
                    f"{rng.randrange(99)}:{rng.randrange(60):02}.{rng.randrange(100):02} {word_line(rng, 60)}"
                )
                out.append(row[:cols] + f"{ESC}[K\r\n")
            return "".join(out)
        if self.name == "vimscroll":
            return f"{ESC}[{rows - 1};1H\n{highlighted_line(rng, cols)}"
        if self.name.startswith("vimpage"):
            half = rows // 2
            first = 1 if self.frame % 2 else half
            body = "".join(f"{ESC}[{first + row};1H{ESC}[K{highlighted_line(rng, cols)}" for row in range(half))
            if self.name == "vimpage":
                return f"{ESC}[?2026h{body}{ESC}[?2026l"
            return body
        if self.name == "idle":
            return ""
        if self.name == "spinner":
            return f"{ESC}[{rows};1H{SPINNER[self.frame % 4]}"
        if self.name == "dense":
            out = [f"{ESC}[H"]
            shift = self.frame * 7
            for row in range(rows):
                for col in range(cols):
                    red, green, blue = (col * 5 + shift) % 256, (row * 9 + shift) % 256, (col + row * 3) % 256
                    out.append(f"{ESC}[38;2;{blue};{red};{green};48;2;{red};{green};{blue}m{chr(65 + (col + row + self.frame) % 26)}")
                if row + 1 < rows:
                    out.append("\r\n")
            out.append(f"{ESC}[0m")
            return "".join(out)
        raise SystemExit(f"unknown workload {self.name}")


def emit(args):
    emitter = Emitter(args.name, args.seconds)
    edctl = [args.edctl, "--socket", args.socket]
    interval = 1.0 / WORKLOADS[args.name]
    emitter.setup()
    time.sleep(WARMUP)
    subprocess.run(edctl + ["perf-reset"], check=True, stdout=subprocess.DEVNULL)
    start = time.monotonic()
    updates = 0
    while True:
        deadline = start + emitter.frame * interval
        if deadline - start >= args.seconds:
            break
        time.sleep(max(0.0, deadline - time.monotonic()))
        text = emitter.update()
        if text:
            emitter.write(text)
            updates += 1
    time.sleep(0.05)
    perf = json.loads(subprocess.run(edctl + ["perf", "--json"], check=True, capture_output=True).stdout)
    emitter.teardown()
    result = {"updates": updates, "cols": emitter.cols, "rows": emitter.rows, "perf": perf}
    with open(args.out + ".tmp", "w") as file:
        json.dump(result, file)
    os.rename(args.out + ".tmp", args.out)


def row(name, result):
    cpu, frames = result["perf"]["cpu"], result["perf"]["frames"]
    count = max(frames["frames"], 1)
    return {
        "workload": name,
        "grid": f"{result['cols']}x{result['rows']}",
        "updates": result["updates"],
        "frames": frames["frames"],
        "draw_ms": round(frames["draw"]["mean_ms"], 2),
        "build_ms": round(frames["build"]["mean_ms"], 2),
        "paint_ms": round(frames["paint"]["mean_ms"], 2),
        "present_ms": round(frames["present"]["mean_ms"], 2),
        "draw_p95_ms": round(frames["draw"]["p95_ms"], 2),
        "lines_shaped": frames["shaped_lines"],
        "minstr_per_frame": round(cpu["instructions"] / count / 1e6, 1),
        "main_thread_pct": round(100 * cpu["main_thread_ms"] / cpu["wall_ms"], 1),
    }


def run(args):
    edctl = os.path.abspath(args.edctl)
    names = args.only.split(",") if args.only else list(WORKLOADS)
    work = tempfile.mkdtemp(prefix="terminal-bench-")
    project = os.path.join(work, "project")
    os.mkdir(project)
    launched = subprocess.run([edctl, "launch", "--fresh", project], check=True, capture_output=True, text=True).stdout
    socket = next(line.split(" ", 1)[1] for line in launched.splitlines() if line.startswith("socket "))
    control = [edctl, "--socket", socket]

    def ctl(*command):
        return subprocess.run(control + list(command), check=True, capture_output=True, text=True).stdout

    rows = []
    try:
        ctl("resize", str(WINDOW[0]), str(WINDOW[1]))
        for _ in range(20):
            ctl("action", "mode::Terminal")
            if any(pane["has_focus"] for pane in json.loads(ctl("state"))["workspace"]["terminal_panes"]):
                break
            time.sleep(0.2)
        else:
            raise SystemExit("the terminal never took focus")
        time.sleep(1.0)
        for name in names:
            out = os.path.join(work, name + ".json")
            ctl("type", f" clear; python3 {os.path.abspath(__file__)} emit {name} {args.seconds} {edctl} {socket} {out}")
            ctl("keys", "enter")
            deadline = time.monotonic() + args.seconds + 20
            while not os.path.exists(out):
                if time.monotonic() > deadline:
                    raise SystemExit(f"{name} did not finish")
                time.sleep(0.1)
            with open(out) as file:
                rows.append(row(name, json.load(file)))
            time.sleep(0.3)
    finally:
        subprocess.run(control + ["quit"], capture_output=True)

    header = "workload         grid    updates frames  draw (build, paint), present  p95   shaped  Minstr/frame  main%"
    print(header)
    for r in rows:
        print(
            f"{r['workload']:<16} {r['grid']:<7} {r['updates']:>7} {r['frames']:>6}  "
            f"{r['draw_ms']:>5.2f} ({r['build_ms']:.2f}, {r['paint_ms']:.2f}), {r['present_ms']:.2f}"
            f"{'':5}{r['draw_p95_ms']:>6.2f} {r['lines_shaped']:>7} {r['minstr_per_frame']:>13} {r['main_thread_pct']:>6}"
        )
    if args.json:
        with open(args.json, "w") as file:
            json.dump(rows, file, indent=1)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "emit":
        parser = argparse.ArgumentParser()
        parser.add_argument("emit")
        parser.add_argument("name")
        parser.add_argument("seconds", type=float)
        parser.add_argument("edctl")
        parser.add_argument("socket")
        parser.add_argument("out")
        emit(parser.parse_args())
        return
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--edctl", required=True, help="edctl of the build to measure; `ed` is taken from next to it")
    parser.add_argument("--seconds", type=float, default=3.0, help="length of each workload")
    parser.add_argument("--only", help="comma-separated workload names")
    parser.add_argument("--json", help="also write the rows to this file")
    run(parser.parse_args())


if __name__ == "__main__":
    main()
