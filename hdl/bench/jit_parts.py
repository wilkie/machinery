#!/usr/bin/env python3
"""Compiled code's host instructions by the part of a step they belong to.

    MACHINE_JIT_BIN=<dir> MACHINE_JIT_PERFMAP=1 perf record -e instructions:u -c 2000003 -o run.data <test binary> ...
    perf script -i run.data -F ip > ips.txt
    jit_parts.py <dir> ips.txt <host instructions a guest instruction> [<step names>...]

The JIT core tags a compiled step's code with the step and its part
(`Em::part`: its gate and checks, its decode state and fetch, its timing
entry and semantics, its retiring); `MACHINE_JIT_BIN` writes each run's
code and that map, `MACHINE_JIT_PERFMAP` where each run's code is. This
gives a profile's samples by part, scaled to the figure given (the run's
host instructions a guest instruction, as `i386/window.sh` measures it),
and, for a single run of a few steps (a benchmark's loop), each step's.
Code with no tag is a run's entry and ways out and what the optimised
tier and the emitter's passes made anew.
"""
import bisect, collections, glob, sys

d, ips, hg, names = sys.argv[1], sys.argv[2], float(sys.argv[3]), sys.argv[4:]
maps = []
for f in glob.glob("/tmp/perf-*.map"):
    for l in open(f):
        w = l.split()
        maps.append((int(w[0], 16), int(w[1], 16), w[2]))
maps.sort()
starts = [m[0] for m in maps]
steps = {}
for f in glob.glob(d + "/*.steps"):
    steps[f.split("/")[-1][:-6]] = [(int(a, 16), int(b, 16), int(k)) for a, b, k in (l.split() for l in open(f))]
PARTS = ["gate and checks", "decode state, fetch", "timing entry, semantics", "retiring"]
tot = inrun = 0
part = collections.Counter()
bystep = collections.defaultdict(collections.Counter)
for l in open(ips):
    ip = int(l, 16)
    tot += 1
    i = bisect.bisect_right(starts, ip) - 1
    if i < 0 or ip >= maps[i][0] + maps[i][1]:
        continue
    inrun += 1
    off, loc = ip - maps[i][0], -1
    for a, b, k in steps.get(maps[i][2], []):
        if a <= off < b:
            loc = k
            break
    if loc < 0 or loc >= 1 << 31:
        part["(no tag: entry, ways out, code made anew)"] += 1
        continue
    name = PARTS[loc & 7] if loc & 7 < 4 else "?"
    part[name] += 1
    bystep[loc >> 3][name] += 1
print(f"{tot} samples, {100 * inrun / tot:.1f}% in compiled code")
for k, v in part.most_common():
    print(f"  {hg * v / tot:6.1f}  {k}")
print(f"  {hg * (tot - inrun) / tot:6.1f}  outside compiled code")
if names:
    n = len(names)
    for st in sorted(bystep):
        c = bystep[st]
        nm = names[st] if st < n else str(st)
        print(f"  {nm:14} {hg * n * sum(c.values()) / tot:6.1f} each time: " + ", ".join(f"{k.split(',')[0]} {hg * n * v / tot:.1f}" for k, v in c.most_common()))
