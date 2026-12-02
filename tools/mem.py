#!/usr/bin/env python3
"""What a run costs in memory: the whole process tree, from /proc.

`tools/mem.py <pid>` prints the tree under <pid> (the browser's own process,
its WebKit web processes and the network process) with, for each:

  rss      what Linux counts as resident, shared library pages and all
  pss      its share of them: shared pages split between the processes
  private  pages only it has (dirty + clean private), the real cost

PSS and private are the numbers to compare, not RSS: most of a WebKitGTK
run's RSS is the engine's file-backed text, counted again in every process
and evictable under pressure.
"""

import os
import sys


def kids(pid, seen=None):
    """pid and everything under it."""
    seen = seen if seen is not None else []
    seen.append(pid)
    try:
        with open(f"/proc/{pid}/task/{pid}/children") as f:
            for child in f.read().split():
                kids(int(child), seen)
    except OSError:
        pass
    return seen


def name(pid):
    try:
        with open(f"/proc/{pid}/cmdline", "rb") as f:
            args = f.read().split(b"\0")
        first = os.path.basename(args[0].decode(errors="replace"))
        rest = [a.decode(errors="replace") for a in args[1:] if a]
        # WebKit's helpers are told what they are in their arguments.
        for a in rest:
            if "Process" in a or a.startswith("-"):
                return f"{first} {a}"[:48]
        return first[:48]
    except OSError:
        return "?"


def rollup(pid):
    """rss, pss, private in KiB, or None if the process went away."""
    try:
        with open(f"/proc/{pid}/smaps_rollup") as f:
            lines = f.read().splitlines()
    except OSError:
        return None
    want = {"Rss": 0, "Pss": 0, "Private_Clean": 0, "Private_Dirty": 0}
    for line in lines:
        key, _, rest = line.partition(":")
        if key in want:
            want[key] = int(rest.split()[0])
    return want["Rss"], want["Pss"], want["Private_Clean"] + want["Private_Dirty"]


def mib(kib):
    return kib / 1024.0


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: mem.py <pid>")
    top = int(sys.argv[1])
    rows, total = [], [0, 0, 0]
    for pid in kids(top):
        got = rollup(pid)
        if not got:
            continue
        rows.append((pid, name(pid), got))
        for i in range(3):
            total[i] += got[i]
    print(f"{'pid':>7}  {'rss':>8}  {'pss':>8}  {'private':>8}  process")
    for pid, who, (rss, pss, priv) in rows:
        print(f"{pid:>7}  {mib(rss):8.1f}  {mib(pss):8.1f}  {mib(priv):8.1f}  {who}")
    print(
        f"{'total':>7}  {mib(total[0]):8.1f}  {mib(total[1]):8.1f}  {mib(total[2]):8.1f}"
        f"  {len(rows)} processes"
    )


if __name__ == "__main__":
    main()
