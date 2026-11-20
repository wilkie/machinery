# Ours against DOSBox, technique by technique

2026-11-20. What DOSBox's dynamic core does to be quick, what we have
for each (exact, or as a concession a profile makes), what each
measured here, and what the measurements say is left. The survey of
what emulators concede is `../emulator-concessions/README.md`; every
figure here has its entry in `../../bench/CHRONICLE.md`.

DOSBox is 0.74-3 as `bench/i386/build_dosbox.sh` builds it; its dynamic
core on x86-64 is `core_dynrec` (`src/cpu/core_dynrec.cpp`,
`core_dynrec/`). Ours is the 386 AT (`targets/i386/board.machine`) on
the free ROMs.

## Where we stand

Host instructions a guest instruction, not drawing, each game's short
window (`bench/i386/window.sh`; DOSBox at the same guest instructions
an emulated second, `bench/i386/compare_games.py`):

| | Lemmings | Jetpack | One Must Fall |
|---|---|---|---|
| `coarse` | 94.2 | 139.7 | 88.8 |
| `loose` | 90.4 | 126.3 | 81.0 |
| DOSBox dynamic | 63 | 59 | 35 |
| DOSBox normal | 116 | 113 | 105 |

`coarse` was 107, 150 and 92 on 2026-11-16. `loose` is 1.4, 2.1 and 2.3
times DOSBox's dynamic core (as measured 2026-11-16 and again below),
and under its normal core in all three.

Five-minute windows (Lemmings 40 s to 340 s, Jetpack 60 s to 420 s, One
Must Fall 160 s to 460 s; screenshots of both every 10 s show the same
menu or attract loop to the end; `compare_games.py --window`, one run
each, commit 3d2b401):

| not drawing, host instructions a guest instruction | Lemmings | Jetpack | One Must Fall |
|---|---|---|---|
| `jit` (exact) | 163 | 188 | 134 |
| `coarse` | 92 | 129 | 84 |
| `loose` | 88 | 119 | 77 |
| DOSBox dynamic | 63 | 58 | 36 |
| DOSBox normal | 116 | 112 | 105 |

| drawing every frame, G host instructions an emulated second | Lemmings | Jetpack | One Must Fall |
|---|---|---|---|
| `jit` (exact) | 0.63 | 0.78 | 0.79 |
| `coarse` | 0.44 | 0.57 | 0.52 |
| `loose` | 0.43 | 0.53 | 0.49 |
| DOSBox dynamic | 0.39 | 0.35 | 0.33 |
| DOSBox normal | 0.53 | 0.55 | 0.69 |

Over five minutes `loose` is 2 to 5% under its short windows (a longer
window holds fewer compiles and less code not yet compiled a guest
instruction): 1.4, 2.1 and 2.1 times DOSBox's dynamic core not
drawing. Drawing every frame, as a player would have it, it is 1.10,
1.51 and 1.48 times: our drawing costs less than DOSBox's (0.20, 0.11
and 0.07 G an emulated second against 0.22, 0.15 and 0.13, DOSBox's
scaled from one frame in 11), and it is a third to a half of what
DOSBox spends. `loose` is under DOSBox's normal core in all three,
drawing or not; the exact `jit` is under it only in none.

## DOSBox's techniques and ours

| DOSBox's dynamic core | Ours | Measured here |
|---|---|---|
| **A block is translated when it first runs**, by one pass over at most 32 instructions that emits host code as it decodes (`CreateCacheBlock`, `decoder.h`): no intermediate form, no register allocation across instructions. Nothing is interpreted but what it cannot translate. | A run is recorded by the interpreter, replayed by it until entered 16,384 times, then compiled through Cranelift (an IR, passes, register allocation), and again optimised past 1 M steps a step. | A compile costs some 30 M host instructions; a replayed step 513 against a compiled one's 45. Steps not compiled are 2.2 to 3.4% of the windows' steps and an eighth of their host instructions. The threshold is where it should be for this compiler (2026-11-20). **The largest difference left.** |
| **Blocks are linked**: a block's two ways out jump straight into the blocks they led to; a block cleared unlinks those that link to it (`LinkTo`, `Clear`, `cache.h`). The only question at a link is whether cycles are left. | A run is one recorded path of up to 64 instructions; a branch that goes the other way leaves it for the dispatcher, which follows a link or looks the pc up. | A trip is some 80 host instructions, 4 to 7% of steps: 4 to 5 host instructions a guest instruction. Three chains tried (a shim, a cell, a stamp): each check at a run's end costs more than the trips it saves, because what makes a link stale here is asked, not undone (2026-11-16, -19, -20). |
| **Cycles a block**: a block subtracts its instruction count from `CPU_Cycles` once (`dyn_reduce_cycles`); time is instructions. | Time is the bus's: each instruction's clocks, each access's, prefetch overlap. Under `sync: block` the clock is settled at a run's end. | `timing: approximate` alone runs fewer guest instructions an emulated second for the same host instructions each (2026-11-16, retracted as a gain). `aligned_time`: 1.4 to 2.1%. |
| **Devices run by events** in slices of a millisecond that an event cuts short; a register write takes effect when it comes. | `sync: block`, `events: block`, `devices: lazy(10 us)` (`coarse`). | `coarse` over `jit` from power-on: 162.6, 169.3, 254.5 to 129.4, 113.1, 170.2 (Jetpack, Lemmings, One Must Fall). |
| **No segment limits** in real mode or flat protected mode. | `concede: segment_limits` (`trusting`). | 2.2 to 6.1%; every frame, sample and FM entry of the corpus as `coarse`'s (2026-11-19). |
| **Memory by a call** (`mem_readb_checked_drc`): a table over every page gives a host pointer or a handler. | RAM in line (a range test, the host pointer), devices by the bus as described, flattened and folded by the address's place in a bus word. | In line is ahead of DOSBox here. The bus to a device: exact, Lemmings 7.3% (2026-11-19). |
| **Code written**: a page that holds code has a write handler and a map of its code bytes; a byte written 4 times is left to the normal core (`invalidation_map`). | A word of 128-byte blocks a page, tested at every store in line, a byte map behind it. | The test and its shim: 2 to 4% recovered exactly (2026-11-19); with no test at all 1.7 to 6.6% more would go, which is not for sale. |
| **Devices by handler tables**: a port is an index into a table of functions; no bus between. | The processor's bus, the AT bus and the ISA bus as described, each with its time. | A port's shim declared for what it touches: 3 to 4% (2026-11-20). A route outside the model would give 3.5% more in Lemmings and 2% in Jetpack for a time that is not the model's: not taken. |
| **The VGA by lines**: memory is written as it comes and drawn a line at a time at its own events; the status port is worked out from the time. | The VGA as described, caught up before an access unless `devices: lazy`; a planar write keeps a chunky word. | Lemmings: `write_byte` 11.9 host instructions a guest instruction, `read_byte` 4.7, a status read and its catch-up 4.7: a fifth of its window. Not yet taken on. |
| **Lazy flags**, by block. | Flags held as pieces by the emitter, dead ones dropped. | (2026-11-13: lazy flags proper not kept.) |
| **Repeated strings** many iterations at once. | `repeat: bulk` with kernels. | In `blocks` and after. |

## What the measurements say

1. **We are under DOSBox's normal core and 1.4 to 2.1 times its dynamic
   core not drawing, 1.1 to 1.5 times drawing every frame.** The exact gains of the last days (a device access by its
   place in a bus word, a store's code check, a port's shim, the
   board's edges) moved `coarse` 6 to 12%; the concessions a
   description names moved `loose` another 4 to 10%.
2. **What is left is mostly not a concession.** DOSBox's remaining
   advantages in the table are ways of making code, not things it
   leaves out: it translates at once and cheaply, and it links blocks.
   Ours has one expensive compiler and a slow interpreter under it.
3. **So the next technique to take from it is its first one**: a cheap
   translation at first run. Two forms, to be measured before either
   is built:
   - a replay that makes the profile's own concessions (under `sync:
     block` and `events: block` the replay loop still asks for
     interrupts and syncs the devices each step: 178 of its 513 host
     instructions a step);
   - a first tier that costs a tenth of a compile (the instructions'
     own compiled fns called in a row, no IR), so a run is translated
     after tens of entries, not thousands.
4. **Linking needs runs kept another way** (a link undone when it goes
   stale, not asked at each use), which is a redesign of how runs are
   validated; with a trip at 80 host instructions it is worth 4 to 5 a
   guest instruction at most, less than item 3.
5. **The VGA is a fifth of Lemmings** and is the device model's own
   cost: the place for description hints of the kind `conceded` allows
   (a status read from the time alone, a chunky word made when drawn).

## How these are measured

- A window: a run to its end less a run to its start, `perf stat`
  instructions:u, the free ROMs, not drawing unless said; DOSBox's
  cycles set so its normal core runs our guest instructions an
  emulated second in the window, then both of its cores at them.
- Short windows are 50 to 120 emulated seconds and start after
  loading: a compile made before the window is not in it. The long
  windows above are 5 minutes; the corpus benchmark
  (`bench/corpus_bench.py`) runs from power-on and counts everything,
  but has no DOSBox column (DOSBox does not boot our BIOS and DOS).
