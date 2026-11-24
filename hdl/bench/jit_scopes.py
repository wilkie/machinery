#!/usr/bin/env python3
"""Compiled code's host instructions by the scope they were emitted in.

    MACHINE_JIT_SCOPES=1 MACHINE_JIT_BIN=<dir> MACHINE_JIT_PERFMAP=1 perf record -e instructions:u -c 2000003 -o run.data <program> ...
    perf script -i run.data -F ip > ips.txt
    jit_scopes.py <dir> ips.txt <guest instructions> [<period>]

As `jit_parts.py`, finer: with `MACHINE_JIT_SCOPES` a compiled step's code
is tagged with the innermost scope it was emitted in (a lowered fn or
unit: `Em::scope_enter`) as well as its part. Prints a line a scope
(`name<TAB>host instructions`), the parts' names for code in no scope,
`(no tag)` for a run's entry and ways out, `(outside compiled code)` for
the rest: to be read, or taken from another run's to give a window.
"""
import bisect, collections, glob, sys

d, ips = sys.argv[1], sys.argv[2]
period = int(sys.argv[4]) if len(sys.argv) > 4 else 2000003
maps = []
for f in glob.glob("/tmp/perf-*.map"):
    for l in open(f):
        w = l.split()
        maps.append((int(w[0], 16), int(w[1], 16), w[2]))
maps.sort()
starts = [m[0] for m in maps]
steps = {}
for f in glob.glob(d + "/*.steps"):
    rs = sorted((int(a, 16), int(b, 16), int(k)) for a, b, k in (l.split() for l in open(f)))
    steps[f.split("/")[-1][:-6]] = ([r[0] for r in rs], rs)
names = open(d + "/scopes.txt").read().split("\n")
PARTS = ["(step: gate and checks)", "(step: decode state, fetch)", "(step: timing entry, semantics)", "(step: retiring)"]
by = collections.Counter()
for l in open(ips):
    ip = int(l, 16)
    i = bisect.bisect_right(starts, ip) - 1
    if i < 0 or ip >= maps[i][0] + maps[i][1]:
        by["(outside compiled code)"] += 1
        continue
    off, loc = ip - maps[i][0], -1
    st, rs = steps.get(maps[i][2], ([], []))
    j = bisect.bisect_right(st, off) - 1
    if j >= 0 and rs[j][0] <= off < rs[j][1]:
        loc = rs[j][2]
    if loc < 0 or loc >= 1 << 31:
        by["(no tag)"] += 1
    elif loc >> 12:
        by[names[(loc >> 12) - 1]] += 1
    else:
        by[PARTS[loc & 7] if loc & 7 < 4 else "?"] += 1
for k, v in by.most_common():
    print(f"{k}\t{v * period}")
