# Machine: a review of the implementation so far

2026-11-14, at commit `ce2ab7d`. This document reviews the Machine
language, its compiler and the machines described in it against the goals
`SPEC.md` sets, and proposes what to change. It is a companion to the spec,
not a replacement: where it proposes language, the proposal is a sketch to
be settled in `SPEC.md` when built.

Everything stated as a measurement was read from the tree, the chronicle
(`bench/CHRONICLE.md`) or a run made for this review; section 9 says which.

## 1. The goal, restated

`SPEC.md` section 1 asks that one description yield:

1. an **accurate simulator**: externally cycle-accurate, every pin and bus
   signal right on every clock edge;
2. a **fast emulator**: practical and competitive, as accurate as the
   description allows;
3. the supporting tools (assembler, disassembler, decode tables, debugger
   metadata, documentation);

through three levels of semantics per component (`isa`, `model`, `rtl`),
with the compiler deriving between levels and verifying that they agree.

The question this review asks is the one the project now turns on: can a
description be accurate enough for the simulator while saying enough about
concessions for a practical, knowingly inaccurate emulator?

## 2. Where it stands

### 2.1 What is described

| Kind | Described |
|---|---|
| Processors (`isa`) | i286 (real and protected mode), i386 (real, protected, paging with a TLB, virtual-8086), Z80 |
| Processor models | `Cpu286` (queue, decoder and execution unit, timed by schedules), `Cpu386` (a one-dword code buffer, split transfers), `CpuZ80` |
| Buses | ISA, the 8259 request lines, the 286 and 386 local buses, the Z80 bus; hand-written AT bus controllers bridge local to ISA |
| Devices | 8259, 8254, 8237, MC146818, 8042, µPD765, WD1003, POST card, CGA (with bus arbitration and snow), Hercules, EGA, VGA, Sound Blaster, OPL2 |
| Systems | a 286 board and AT, a 286 rig for the traces, 386 boards and an AT with VGA and sound, a Z80 board |

About 14,000 lines of description. The 386 AT boots AMI's BIOS and MS-DOS,
installs DOS to a fixed disk, and runs Lemmings, Jetpack and One Must Fall
with sound.

### 2.2 Accuracy, as measured

| What | Evidence | Result |
|---|---|---|
| Z80 instructions | SingleStepTests, 1,604,000 vectors | all pass |
| Z80 timing | the same vectors' cycle traces | exact to the T-state, all vectors |
| 286 instructions | SingleStepTests real mode | 1,466,751 pass, 4 fail, 11,242 undefined-flag leaks, all explained |
| 286 timing | the traces, through the pipeline model | 98.3% of 130,000 rig vectors exact |
| 386 instructions | SingleStepTests real mode, 1,758,700 vectors | 1,757,673 pass, 29 fail, 997 leaks, all explained |
| 386 timing | the traces, by a timing table alone | 44.2% exact, 77.0% within one clock |
| 286 and 386 protected mode | self-checking programs (108 for the 286, 7 more for the 386) | all pass but one known divergence; no hardware corpus |
| Devices | BIOS POST, DOS, three games; 98 Rust tests in 4,772 lines | pass; no hardware reference |

The instruction level is strong and honestly accounted (the divergences
are listed, not hidden). Below it the evidence thins: the 386's timing is
a table fitted to traces with no pipeline behind it, protected mode has
no hardware ground truth, and no device is checked against a capture of
the real part.

### 2.3 Speed, as measured

Host instructions an emulated second, `lazy` profile, nothing drawn:
Lemmings 0.348 G, Jetpack 0.661 G, One Must Fall 0.579 G (0.414, 0.696
and 0.642 G two days ago). DOSBox's dynamic core spends about 0.17, 0.20
and 0.20 G on the same windows outside drawing (its whole less its
drawing, 2026-11-12): we are at about 2.0, 3.3 and 2.9 times its cost.
The `chk` loop on plain RAM runs at 30 host instructions a guest
instruction, faster than DOSBox's dynamic core ran it on this host.

So the emulator is practical (the games play) and within a small factor of
a tuned one, with the gap now mostly in device access and events, not in
compiled code. The chronicle records 51 approaches, 42 kept and 9 not,
each with numbers.

### 2.4 The spec against the implementation

| Spec | State |
|---|---|
| 3-7: lexing, types, expressions, statements, units | built |
| 8.2 `rtl` bodies, 9 routines | parsed; the checker skips them; no backend; no target has one |
| 8.3 `model` bodies, 8.3a fns, 8.3b `memo fn`, 8.3c `derived` | built |
| 10 buses | roles and transactions at the model level; no wire protocols |
| 11 `isa`: instructions, families, latches, lazy views, timing tables | built |
| 11.2c schedules (cycle-accurate timing) | built; used by the 286 alone |
| 12 systems, clocks, profiles | built for the model level; `default: rtl` cannot be built; the generated `bridge` is not built |
| 12 cores: `decode`, `trace`, `jit` | built |
| 13 tests in the language | `isa` tests built (18 exist, all 286); `rtl` tests not |
| 13 external vectors, timing fit and check | built |
| 13 conformance between levels | not built (`conformance` is an item kind only) |
| 14 assembler, disassembler, documentation, protocol adapters | not built |
| 15 crates | `syntax`, `sema`, `runtime`, `model`, `jit`, `cli` exist; `rtl`, `derive`, `verify` do not; `fmt` and `doc` do not |

## 3. Assessment

The project has built the middle of its design very well and neither end.

**What works.** The architectural level delivers what the spec promised:
one `isa` gives an interpreter, a trace core and a JIT that agree to the
bit (`emulate`, `trace` and `jit` end Lemmings and Jetpack in the same
memory at the same emulated time), checked against millions of hardware
vectors. The model level describes real devices compactly, and a whole AT
boots from it. Hints that change how a thing is computed without changing
what it is (`lazy view`, `memo fn`, `derived`, `memory: direct`) have
proved the right way to make the emulator fast: each is a declaration, the
compiler does the rewriting, and the result is checked. The discipline of
recording every approach with its numbers, kept or not, is the project's
best habit.

**What is missing at the accurate end.** There is no wire level. No
component has an `rtl` body, nothing can run one, and nothing in the tree
produces a pin or a bus signal per clock. "Accurate simulator" therefore
means, in practice, the model level with timing tables: architecturally
exact, cycle-approximate (very good for the Z80 and 286, fair for the
386), with devices as their author understood them.

**What is missing at the emulator end.** Concessions exist and work, but
they are named by mechanism (`sync: block`, `events: block`, `repeat:
bulk`, `devices: lazy`), not by what an observer may then see differ, and
nothing in the language or the tools checks or reports the difference.
That check has been done by hand all along (end-state hashes, screenshots)
and is the most valuable test the project has.

**The central finding.** There is no single reference that "exact" means.
The session's exactness checks compare the emulator profiles with one
another. Against `fast`, the model with the processor's own bus behaviour,
they are already a concession, and a measurable one:

| 240 M steps | `fast` | `emulate` = `trace` = `jit` |
|---|---|---|
| Lemmings: memory hash | 82f1547b95b092d1 | 465c43d9a544405b |
| Lemmings: emulated time | 89.32 s | 89.31 s (14.2 ms less, 0.016%) |
| Jetpack: memory hash | 6429b92736d661ea | 65b84fec71367577 |
| Jetpack: emulated time | 67.98 s | 67.95 s (27.6 ms less, 0.041%) |

This is as designed (`memory: direct` is documented as approximate time)
and small, but it means the word "exact" in the chronicle, the tests and
the generated `EXACT` constant is relative to the emulator's baseline, and
`fast`, the most faithful build there is, is itself checked against
hardware only instruction by instruction, never as a machine.

## 4. Gaps in the design

**G1. The top of the fidelity ladder is undefined.** The spec's accurate
simulator needs `rtl`; the implementation's most accurate build is a
model. Nothing says which the project now means. The useful observable
that `rtl` would have given, the bus per clock, is produced only by the
286 rig (`trace_*`), by hand, for one processor.

**G2. No named ladder, no single reference.** Eight profiles on the 386
AT form an unstated order of fidelity (`fast`; `emulate`, `trace`, `jit`;
`blocks`, `quantum`; `lazy`; `approx`), each step differing from the last
in a way only its comment says. `fast` is misnamed: it is the slowest and
most faithful.

**G3. Concessions are not described by their effect.** A profile says how
the emulator cheats, not what stays true. `blocks` keeps time exact and
moves when interrupts are seen; `lazy` lets a write to video memory show
on lines drawn before it (3 of Jetpack's 18 screenshots differ). Those
facts live in comments and chronicle entries. The compiler already knows
much of it (which handlers read what a tick writes is how `devices:
lazy` decides), but reports none of it.

**G4. Devices have no ground truth.** Processors are checked against
captured hardware; devices against software that happens to run. A VGA
that boots a BIOS and draws three games right is not thereby a VGA. There
is no format for device captures, no device-level test in the language
(its 18 `test` blocks are all on the 286's ALU and instructions), and no
differential run against a reference emulator.

**G5. The 386's timing has no model behind it.** 44% exact against 98%
for the 286, because the 286 has a pipeline model with schedules and the
386 a fitted table. Every 386 emulation result rests on that table.

**G6. State that is a function of time is modelled as state that ticks.**
The VGA's beam, the PIT's counters and the retrace bits are closed-form
in time, yet are advanced by ticks and caught up before every read: a
status poll costs about 240 host instructions, most of them the
catch-up before it, and Lemmings and Jetpack spend 10 to 15% of their
time polling. The language
cannot say "this value is this function of the clock, and holds until
then".

**G7. The host has no place in the language.** Framebuffers (`mem
frame`), frame counters, `draw_every` and the keyboard's `key` fn sit in
the hardware's description as ordinary state because there is nowhere
else (spec question 9). Tests reach into models' fields (`vga.planes`),
which `derived` state now makes fragile: a field poked from outside is
not followed.

**G8. Verification as a language feature is mostly unbuilt.** Principle 3
of the spec. What exists is vectors (excellent) and Rust test files beside
the descriptions. The 386 and Z80 have no in-language tests at all, and
the differential tests that guard the JIT (random programs, end states)
are hand-written per target.

## 5. Oversteps to correct

**O1. `SPEC.md` has become three documents.** Its header still reads
"Nothing here is implemented". Section 12 is a running implementation log
with benchmark anecdotes in it ("Jetpack's far transfers set `CS_REAL`...
7.8% cheaper"), the toolchain table lists crates that do not exist, and
the derivation table promises an assembler. A reader cannot tell what the
language is from what one build of the compiler does. Split it: the
language (normative, short), the implementation (how the cores, the
flattening and the JIT contract work), and the chronicle (measurements).

**O2. Emulator state in the hardware's description.** `derived` removed
most of it this week. What remains by hand: the VGA's status memo
(`st_lo`, `st_hi`, `st_val`) and its `adv_end`/`adv_total` fast path; the
host's knobs (G7); and on the 386, `CS_REAL`, `istream { window }` and
`mem { direct, wait }`, which are honest hints but are written inside the
description, not beside it.

**O3. The semantics are lowered twice.** `gen.rs` writes the interpreter
and `gen/lower.rs` writes the JIT's emitter "following the interpreter's
code rule for rule". Two hand-kept translations of the same HIR agree only
because random-program tests say so. Every new HIR form (this week:
`lazy view` matches, `derived` blocks) must be right in both.

**O4. Behaviour behind environment variables and constants.** 23
`MACHINE_*` switches and a handful of thresholds (a run compiled after
16,384 entries, optimised after a million steps a step, trial inlining at
400 and 1,000 IR instructions, speculation on registers "three or fewer
instructions write") shape what is generated and how it runs. The test
suite runs the JIT at other thresholds (`MACHINE_JIT_HOT=64`) than a user
gets, so the configuration tested is not the one shipped. One such
heuristic already failed silently this week (the speculation rule ended a
run at every ALU operation once flags became hidden registers: ten times
slower, and still exact, so no test noticed).

**O5. The generator's shape.** Four files of 3,000 to 4,300 lines each
(`gen.rs`, `gen/system.rs`, `check/isa.rs`, `emit.rs`) writing Rust as
format strings. Generated crates are 50,000 lines; a wrong brace is found
by `rustc`, a wrong meaning by a game. This has held because one author
holds it; it will not take a second.

**O6. Performance work fitted to three games on one board.** The
flattening, the far paths and the kernels are general in form, but what
was built was chosen by Lemmings, Jetpack and One Must Fall on the 386
AT, and several thresholds were set by a DOS boot. The 286 AT and the Z80
board have not been measured since. Some of the week's gain may not carry.

**O7. A flaky round was diagnosed by inference.** A full round failed once
under `jit` while other builds ran beside it, passed alone, and was
recorded as memory pressure. Probably so, but a test that can fail that
way should say why (an exit status, an out-of-memory marker), or the next
real intermittent failure will be waved through.

## 6. Techniques to attempt

In the order this review would take them.

### 6.1 Name the ladder and give it one reference

Rename the profiles for what they keep, and say which is the reference:

| Proposed | Now | Keeps |
|---|---|---|
| `reference` | `fast` | the model as described: the processor's own bus behaviour, devices at every access |
| `emulate` (cores `decode`, `trace`, `jit`) | `emulate`, `trace`, `jit` | every architectural result; time within the stated bound of `reference` |
| `events` | `blocks`, `quantum` | `emulate`'s time; interrupts and devices seen at run boundaries |
| `video` | `lazy` | `events`, with video memory ahead of the beam |
| `loose` | `approx` | nothing stated |

Then make "exact" mean equal to `reference`, and give the emulator's
baseline its own word.

### 6.2 Concessions as contracts, checked by a generated harness

Let a system name what an observer can see, and a profile state what it
keeps of each against another profile:

```
observe At386Vga {
    ram     = ram.cells           at halt;
    time    = now                 at halt;
    picture = vga.frame           at vga.frames;      // each completed frame
    sound   = sb.pcm              at halt;
}

profile video { ...; devices: lazy;
    keeps of events { ram: equal; time: equal; sound: equal;
                      picture: within 200 dots of a frame; } }
```

`machine conform --system At386Vga --profiles events,video --run
lemm.img --steps 240M` then generates the harness that this week's
`ex.sh` and screenshot comparisons were: run both, compare each
observable where declared, report the first difference. This is section
13's conformance, generalised from pairs of levels to pairs of profiles,
and it is what would make a concession *described*: its statement is in
the description, and a build that breaks it fails.

The same pass should print, per profile, what the compiler can already
derive: which devices' handlers read tick-written state (and so where
batching can be observed), which transactions lose their catch-up, which
instructions' interrupts move.

### 6.3 Overlays: emulator refinements beside the description

For what is neither a hint nor `derived` (the status memo, `adv_end`):

```
refine Vga for emulation {
    state st_lo: u32 = 0; state st_hi: u32 = 0; state st_val: u8 = 0;
    fn status() -> u8 { ... }
}
```

in a separate file. `reference` ignores overlays; the conform harness of
6.2 proves each overlay keeps what its profile claims. With that, the
rule can be stated and enforced: a hardware description holds only the
hardware's state.

### 6.4 State as a function of time

```
timed pos: u32 = ticks(dot) % (line_dots() * t.frame_lines);
```

A `timed` value is read by computing it from the clock; nothing ticks to
keep it, so reads need no catch-up. Where an expression over it is a
comparison with constants (the display and retrace bits), the compiler
can also derive **when it next changes**. That gives two things at once:
the device's deadline without a hand-written `on tick -> u32`, and an
exact idle-loop skip: a compiled loop whose only effect is reading such a
value and branching on it can be advanced to the change in one step,
registers as the last trip would leave them. This is the largest speed
lever left for the real-mode games and removes hand-written machinery
rather than adding it.

### 6.5 The bus per clock, without `rtl`

Decide what replaces the wire level's promise. The 286 rig already
reconstructs bus cycles from the model and compares them with hardware
traces. Generalise it: every bus transaction a model makes has a
protocol (states, strobes, waits), so a `reference` build can emit the
bus per clock from the model, and `machine vectors` can compare it. That
gives "externally cycle-accurate" a test at the level that exists. Then
either write one small `rtl` component end to end (an 8254) to prove the
three-level idea and the conformance harness, or strike `rtl`, routines
and wire protocols from the spec as not planned.

### 6.6 A pipeline model for the 386

Do for the 386 what was done for the 286: schedules and a processor
model fitted to the traces (prefetch, decode, the 16-bit bus). The 286
went from 73% to 98% exact this way. Until then every 386 timing result
is ±1 clock on a quarter of instructions.

### 6.7 Ground truth for devices

In rising cost: (a) `test ... on Vga` in the language: drive transactions,
run clocks, expect state and output, so device behaviour is stated beside
the device; (b) a `vectors` format for bus captures (address, data, clock)
replayed against one device; (c) a differential run against a reference
emulator known for accuracy (MartyPC for the CGA, 86Box for the VGA and
the AT's chips) on test programs, compared at the observables of 6.2;
(d) test ROMs and demos that probe timing.

### 6.8 One lowering

Lower the HIR once to a small imperative IR (typed values, places,
branches, calls), and write both the interpreter's Rust and the JIT's
emitter from it. The JIT's known-value folding and the interpreter's
native-width rules then share one definition of each operation, and a
new language feature is implemented once.

### 6.9 Host interface

Name a component's outputs and controls to the host (spec question 9):

```
output picture: frame(vga.frame, width: frame_width, height: frame_height) at frames;
control draw_every: u32 = 1;
input key(scancode: u8);
```

Bindings, the screenshot tests and the `observe` blocks of 6.2 then use
one declared interface, and tests stop reaching into models' fields.

### 6.10 Knobs into the description

Move what changes behaviour (compile thresholds, trial budgets,
flattening, speculation) into a `tune` block of the profile, printed in
the generated crate, and test the profile as shipped. Keep environment
variables for diagnostics alone. Replace the speculation heuristic with a
declaration (`speculate CR0, CS_REAL;`) or a measurement, and have the
JIT report what it speculated on and how often a guard failed.

## 7. Proposed order

1. **Hygiene** (days): split `SPEC.md` (O1); rename the profiles and fix
   the meaning of "exact" (6.1); add `fast`-against-`emulate` to the
   round so the baseline's distance from the reference is tracked.
2. **Contracts and `machine conform`** (6.2): turns the week's manual
   checks into the language's central feature. Everything after leans on
   it.
3. **Overlays and the host interface** (6.3, 6.9): finishes what
   `derived` started; the hardware description is then clean.
4. **`timed` state** (6.4): deadlines and the idle-loop skip from one
   declaration.
5. **The bus per clock and the 386 pipeline** (6.5, 6.6): raises the
   accurate end to what the 286 already has, and settles `rtl`.
6. **Device ground truth** (6.7), starting with in-language device tests.
7. **One lowering** (6.8) and the knobs (6.10), before the generator
   grows further.

## 8. What would count as done

- A reader can say, for any profile, what it keeps and what it gives up,
  from the description alone, and a tool confirms it on a run.
- "Exact" has one meaning, and the most faithful build is checked as a
  machine against something outside the project.
- No state in a hardware description exists only for the emulator.
- The 386's timing is within a clock on at least 95% of the traces.
- Each device has tests stated in the language, and at least one has been
  compared with a capture or a reference emulator.
- The spec describes the language; a new contributor can find what is
  built without reading the chronicle.

## 9. Evidence

- Inventory, line counts, profiles, switches, constants and test counts:
  read from the tree at `ce2ab7d`.
- 386 vectors and timing: `machine vectors --isa I386 --quiet` over all
  941 real-mode files, and `--timing`, at `aff6e1c` and at the current
  tree (2026-11-13): identical.
- `trace` end states at `aff6e1c` and now, Lemmings and Jetpack to 240 M
  steps: identical, and equal to `jit`.
- `fast` against `emulate`: generated and run for this review
  (`play_disk`, `PLAY_STEPS=240000000`, nothing drawn); the time unit
  from `bench_compare`'s emulated seconds.
- Game costs: `win.sh` windows (N seconds less M, `perf stat`
  instructions), 2026-11-13. DOSBox figures: the chronicle's table of
  2026-11-12, its whole less its drawing.
- 286 and Z80 figures: `SPEC.md`, the targets' notes and the project's
  earlier records; not re-run for this review.
