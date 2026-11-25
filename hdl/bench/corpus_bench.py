#!/usr/bin/env python3
"""What a profile costs the host, measured over the corpus's workloads.

    corpus_bench.py [--profiles lazy[,blocks,...]] [--corpus a.corpus ...]
                    [--cold [--warm 10000000] [--steps 20000000]]
                    [--out DIR] [--tsv FILE] [--quiet]

For each corpus manifest (default: every hdl/corpus/*.corpus) and each
profile, the system is built and the manifest's workload run under perf.

By default, the workload as the manifest derives it: from power-on under
the profile itself, to each of the points where the manifest saves a
state (its STATE_EVERY, to its PLAY_STEPS, with its keys). The host's
instructions between two points are those runs' difference: a window a
state, the compiled code as warm as a machine that has run that far has
it. The first window (the boot) is reported and left out of the case's
figure.

With `--cold`, from the saved states instead (derived as `machine conform
--corpus` derives them, by the accurate machine, and checked): each
profile is run from each state for `--warm` steps and for `--warm` +
`--steps`, and the difference reported. A machine just loaded has
compiled nothing, and a JIT core takes some hundred million guest
instructions to be as fast as it gets: this is what a stretch after a
load costs, not what the profile costs at length.

The frame is not drawn (PLAY_DRAW=0), as the other measurements here.
Reported per window and per case: host instructions a guest instruction,
and host instructions an emulated second (the G figures of the chronicle;
a case's is its windows' host instructions over their emulated time).

Everything it runs comes from a clone: media/fetch.sh and media/build.sh
first. Needs a perf that counts instructions (perfbin.py).
"""
import argparse, glob, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
HDL = os.path.abspath(os.path.join(HERE, ".."))
sys.path.insert(0, os.path.join(HERE, "i386"))
import perfbin

p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
p.add_argument("--profiles", default="lazy")
p.add_argument("--corpus", nargs="*", default=sorted(glob.glob(os.path.join(HDL, "corpus", "*.corpus"))))
p.add_argument("--cold", action="store_true", help="from each saved state, not from power-on")
p.add_argument("--warm", type=int, default=10_000_000)
p.add_argument("--steps", type=int, default=20_000_000)
p.add_argument("--out", default=os.path.join(HDL, "target", "machine", "conform"))
p.add_argument("--tsv", help="write every state's figures here")
p.add_argument("--quiet", action="store_true", help="a line a case, not a line a state")
a = p.parse_args()
PERF = perfbin.find()
MACHINE = os.path.join(HDL, "target", "release", "machine")
LIMIT = "ulimit -v 12000000; "


def sh(cmd, **kw):
    return subprocess.run(["bash", "-c", LIMIT + cmd], **kw)


def manifest(path):
    """The lines of a manifest this needs: paths from its directory."""
    d = os.path.dirname(os.path.abspath(path))
    m = dict(name=os.path.splitext(os.path.basename(path))[0], sources=[], media={}, derive={}, path=path)
    for line in open(path):
        w = line.split("#")[0].split()
        if not w:
            continue
        if w[0] == "source":
            m["sources"] += [os.path.normpath(os.path.join(d, f)) for f in w[1:]]
        elif w[0] == "media":
            m["media"][w[1]] = os.path.normpath(os.path.join(d, w[2]))
        elif w[0] == "derive":
            m["derive"][w[1]] = w[2]
        elif w[0] in ("system", "test"):
            m[w[0]] = w[1]
        elif w[0] == "harness":
            m["harness"] = os.path.normpath(os.path.join(d, w[1]))
    return m


def quote(s):
    return "'" + s.replace("'", "'\\''") + "'"


if not os.path.exists(MACHINE):
    sys.exit(f"no {MACHINE}: cargo build --release -p machine-cli")
cases = [manifest(c) for c in a.corpus]
# (`--cold`) The states, derived (or found derived) and checked.
for m in cases if a.cold else []:
    r = sh(f"{quote(MACHINE)} conform --corpus {quote(m['path'])} --derive --out {quote(a.out)}", capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(r.stdout + r.stderr)
    m["states"] = sorted(glob.glob(os.path.join(r.stdout.strip().splitlines()[-1], "*.bin")))

# A build a (system, profile): the harness as a test binary.
bins = {}
for m in cases:
    for prof in a.profiles.split(","):
        key = (m["system"], prof, tuple(m["sources"]), m["harness"])
        if key in bins:
            continue
        d = os.path.join(a.out, f"bench-{m['system']}-{prof}")
        print(f"building {m['system']} under {prof}", file=sys.stderr)
        r = sh(f"{quote(MACHINE)} build --system {m['system']} --profile {prof} --out {quote(d)} " + " ".join(quote(s) for s in m["sources"]),
               capture_output=True, text=True)
        if r.returncode != 0:
            sys.exit(r.stdout + r.stderr)
        os.makedirs(os.path.join(d, "tests"), exist_ok=True)
        dest = os.path.join(d, "tests", "bench.rs")
        src = open(m["harness"]).read()
        if not os.path.exists(dest) or open(dest).read() != src:
            open(dest, "w").write(src)
        r = sh(f"CARGO_TARGET_DIR={quote(os.path.join(d, 'target'))} cargo test -q --release --manifest-path {quote(os.path.join(d, 'Cargo.toml'))} "
               "--test bench --no-run --message-format=json", capture_output=True, text=True)
        exe = re.findall(r'"executable":"([^"]+/bench-[0-9a-f]+)"', r.stdout)
        if r.returncode != 0 or not exe:
            sys.exit(f"{prof}: the build failed\n{r.stderr[-3000:]}")
        bins[key] = exe[-1]


def run(exe, m, state, steps):
    """Host instructions and the emulated time at the end, `steps` from
    `state` (None: from power-on, as the manifest derives)."""
    env = dict(os.environ)
    for k in ("CONFORM_OUT", "STATE_SAVE", "STATE_LOAD", "STATE_EVERY", "PLAY_KEYS", "PLAY_SHOTS"):
        env.pop(k, None)
    env.update(m["media"], PLAY_DRAW="0")
    if state is None:
        env.update({k: v for k, v in m["derive"].items() if k != "STATE_EVERY"})
    else:
        env["STATE_LOAD"] = state
    env["PLAY_STEPS"] = str(steps)
    r = sh(f"{quote(PERF)} stat -x, -e instructions:u -o /dev/stderr {quote(exe)} --include-ignored --nocapture --exact {m['test']}",
           env=env, capture_output=True, text=True)
    host = re.search(r"^(\d+),,instructions", r.stderr, re.M)
    t = re.search(r"emulated_seconds ([0-9.]+)", r.stdout)
    if r.returncode != 0 or not host or not t:
        sys.exit(f"{m['name']} to {steps}: the run failed\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}")
    return int(host.group(1)), float(t.group(1))


rows = []
if a.cold:
    print(f"{a.steps / 1e6:g} M guest instructions from each saved state, after {a.warm / 1e6:g} M; undrawn")
else:
    print("from power-on, a window a state of the manifest; undrawn")
for prof in a.profiles.split(","):
    print(f"{prof}:")
    for m in cases:
        exe = bins[(m["system"], prof, tuple(m["sources"]), m["harness"])]
        # (name, host instructions, guest instructions, emulated seconds, counted in the case's figure)
        windows = []
        if a.cold:
            for st in m["states"]:
                h0, t0 = run(exe, m, st, a.warm)
                h1, t1 = run(exe, m, st, a.warm + a.steps)
                windows.append((os.path.splitext(os.path.basename(st))[0], h1 - h0, a.steps, t1 - t0, True))
        else:
            every, total = int(m["derive"]["STATE_EVERY"]), int(m["derive"]["PLAY_STEPS"])
            h0, t0 = run(exe, m, None, 0)
            for k in range(1, total // every + 1):
                h1, t1 = run(exe, m, None, k * every)
                windows.append((f"to {k * every / 1e6:g} M", h1 - h0, every, t1 - t0, k > 1))
                h0, t0 = h1, t1
        for name, host, guest, secs, counted in windows:
            rows.append((prof, m["name"], name, host, guest, secs))
            if not a.quiet:
                print(f"    {m['name']:10} {name:>18}: {host / guest:7.1f} host/guest, {host / secs / 1e9:6.3f} G/s ({secs:.2f} s emulated)"
                      + ("" if counted else "  (the boot: not in the case's figure)"))
        c = [w for w in windows if w[4]]
        per = [w[1] / w[2] for w in c]
        print(f"  {m['name']:10} {len(c)} windows: {sum(w[1] for w in c) / sum(w[2] for w in c):6.1f} host/guest "
              f"(least {min(per):.1f}, most {max(per):.1f}); {sum(w[1] for w in c) / sum(w[3] for w in c) / 1e9:.3f} G an emulated second")
if a.tsv:
    with open(a.tsv, "w") as f:
        f.write("profile\tcase\twindow\thost_instructions\tguest_instructions\temulated_seconds\n")
        for r in rows:
            f.write("\t".join(str(x) for x in r) + "\n")
