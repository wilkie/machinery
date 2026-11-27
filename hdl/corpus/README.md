# The conformance corpus

Workloads the profiles' contracts are judged over (SPEC 12.3): each
`*.corpus` here is a manifest naming a system, the media it runs (by
SHA-256), how far to run it, and a fingerprint of each state the accurate
machine saves on the way. Neither the media nor the states are in the
repository: the media are fetched and built by `media/` at the
repository's root, and the states are derived from power-on.

    sh ../media/fetch.sh && sh ../media/build.sh --check    # once, from hdl/
    cargo build --release -p machine-cli
    for c in corpus/*.corpus; do
        ./target/release/machine conform --corpus $c
    done

For a manifest, `machine conform --corpus`:

1. checks that each medium is there and is the one named;
2. builds the `from` profile (`reference`: the accurate machine) and runs
   the harness under it from power-on, saving the machine's state every so
   many steps (kept under `target/machine/conform/corpus/<name>`, or
   `--out`, with a stamp of the build, the harness and the media that
   made them; derived again when any of those changed, or when they are
   not the ones named);
3. checks each state's fingerprint against the manifest's `state` lines:
   a difference means the accurate machine no longer does what it did
   (or holds other state) and is an error, which `--record` accepts by
   writing the new fingerprints to the manifest;
4. runs every profile named (and those they keep of) from each state for
   the `stretch`, and compares each with the profile it keeps of by its
   contract's `local` relations, as `--from-states` does.

| corpus | what | states |
|-|-|-|
| `lemmings` | Xmas Lemmings 1992: boot, titles, menu | 12, every 25 M instructions |
| `jetpack` | Jetpack 1.5: boot, title, attract mode (samples, FM) | 12, every 33 M |
| `omf` | One Must Fall: 2097 from the fixed disk: boot, intro, Enter, main menu | 12, every 60 M |
| `omf486` | the same on the 486 AT (`At486Vga`): boot, intro, the menus, a fight | 12, every 180 M |

All boot FreeDOS 1.4 on the Bochs project's LGPL BIOS and the LGPL
VGABIOS: nothing that is not free.

A new case is a manifest without `state` lines, run once with `--record`.

The same workloads are what speeds are measured over:
`python3 bench/corpus_bench.py --profiles lazy` runs each manifest's
workload under perf and reports host instructions a guest instruction
and an emulated second, a window between each two state points
(`--cold`: from each saved state).
