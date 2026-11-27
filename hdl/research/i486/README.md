# A 486 machine: a design note

For review; nothing here is built. The exemplar is One Must Fall 2097,
which the 386 AT runs correctly and too slowly: the 386 AT is a 386DX at
25 MHz, and the game wants a 486 at 66.

## What was measured first (2026-11-26)

The 386 AT with only its processor's clock changed (the bus's clock
kept), `loose`, under Node, in a fight of the game:

| processor's clock | guest instructions an emulated second | times real time |
|---|---|---|
| 25 MHz (the machine) | 4.9 M | 5.8 |
| 66 MHz | 10.0 M | 3.6 |
| 100 MHz | 15.8 M | 3.0 |

Both overclocked machines boot (the Bochs BIOS, DOS) and play. From
the two ends, an emulated second costs the host about 0.10 s whatever
the processor does (the devices, the picture) and 0.015 s for each
million guest instructions. A DX2-66 makes some 25 M to 30 M
instructions a second on such code, so the 486 would run at about 1.8
to 2.1 times real time under Node as the emulator is: enough, with
little to spare in a browser, and it says the per-instruction cost is
what to keep working on.

The overclocked 386 is also poorer than its clock says: at 100 MHz it
makes 3.2 times the instructions of 25 MHz, not 4, because bus time
does not shrink. A 486 gets its speed from clocks an instruction, not
only from the clock.

## The machine

An i486DX2-66 on an AT board: a 66 MHz core on a 33 MHz bus, the
on-chip FPU, the 8 KB cache. The board is the 386 AT's with another
processor component (`Cpu486`) and bus bridge: the same system-board
devices, the VGA, the Sound Blaster. No VESA local bus or PCI: nothing
in the corpus wants one, and they are a later note.

## What a 486 is that a 386 is not

1. **Instructions**: BSWAP, XADD, CMPXCHG, INVLPG, INVD, WBINVD (and
   CPUID on later steppings; a DX2 has it or not by stepping: to
   decide, with the reset signature in EDX).
2. **State**: CR0's NE, WP, AM, CD and NW; EFLAGS' AC (and ID where
   CPUID is); the alignment check fault (17); WP makes supervisor
   writes to read-only pages fault; the test registers TR3 to TR5 for
   the cache.
3. **Timing**: a five-stage pipeline. Most register and load or store
   forms take one clock; the 386 takes two or more. Penalties: a clock
   for an index register, a clock when an instruction has both a
   displacement and an immediate, a clock a prefix, a clock when an
   address uses a register the instruction before wrote, and a taken
   branch costs 3 where one not taken costs 1.
4. **The bus**: a transfer is two clocks of the bus's clock (33 MHz),
   and a cache line is filled by a burst of four transfers in five.
   There is no prefetch queue to speak of in the 386's sense: code
   comes from the cache.
5. **The cache**: 8 KB, four ways, 16-byte lines, 128 sets, code and
   data together, write-through. It changes time and nothing else
   (but for INVD and the cache's test registers).
6. **The FPU**: the 387's instructions, on the chip, far faster, with
   native error reporting (CR0.NE) beside the PC's IRQ 13.

## Reusing the 386's instructions

`i386.machine` is one `isa I386 { ... }` of 3,369 lines, and
`timing.machine` is already apart from it: `timing on I386 { ... }`,
an entry by instruction name. So replacing the timing needs nothing
new: a `timing on I486 { ... }` with its own entries.

What the language lacks is a way to say "the 386, and". There is no
extending of an isa today. Proposed:

```
isa I486: I386 {
    // more fields of a register the 386 has
    register CR0 { NE: u1 @ 5; WP: u1 @ 16; AM: u1 @ 18; NW: u1 @ 29; CD: u1 @ 30; }
    register EFLAGS { AC: u1 @ 18; }

    // more instructions
    instruction Bswap { ... }

    // one of the 386's, said again: this one stands in its place
    override fn user_fault(...) -> bool { ... }      // WP
    override instruction Esc { ... }                  // the FPU answers
}
```

- An extending isa has everything of its base: spaces, registers,
  modes, fns, operand kinds, instructions, prefixes.
- A `register` of the base's name adds fields; it cannot change the
  width or a field that is there.
- A new name adds. A name of the base's needs `override`, and without
  it is an error, so that a clash is never silent. An overridden fn is
  called by the base's own code too (that is the point: the page walk
  calls the 486's check).
- `timing on I486` and `schedules on I486` are the 486's alone: no
  entry is inherited. An instruction the 486 has from the 386 with no
  entry is reported, as any is.
- The tools take either: `machine vectors --isa I386` still checks the
  386 against its vectors, and the same vectors, run on `I486`, check
  that extending broke nothing (but for what the 486 does otherwise:
  to list).

The other way, one isa with a parameter (`isa X86<const LEVEL>`), puts
`if LEVEL >= 4` through a description that is now plainly a 386's. I
prefer extending: the 386 stays as it is, and a Pentium later extends
the 486 the same way.

Built (2026-11-26, stage 1; SPEC 11.0b): by putting the base's items
and the extension's together before anything is checked, so that the
checker and the generator see an isa like any other. `I486` is in
`targets/i486/i486.machine`, with nothing in it yet.

Stage 2 (2026-11-27): the 486's instructions and state are in
`targets/i486/i486.machine`; what an override replaces is `base_NAME`
to it; three hooks went into the 386 (the EFLAGS bits an IRET loads,
whether write protection binds the supervisor, which rule the kinds'
`ea` goes by). BSWAP, XADD and CMPXCHG agree with a host processor in
112 cases. The 386's vectors differ on the 486 in PUSHFD, POPFD and
IRETD alone, by AC and ID.

Stage 3 (2026-11-27): `targets/i486/timing.machine` (from the public
list of Intel's counts, by `table.py`) and `targets/i486/at486.machine`
(`At486Vga`: the 386 AT's devices, a 66 MHz core, a 33 MHz local bus,
system memory through a bus of no clocks that stands for a cache that
always hits). `bench/wasm/build.sh PROFILE 486`. It boots the Bochs
BIOS and DOS, and One Must Fall takes it for a 486. In a fight under
Node, `loose`: 27.6 M guest instructions an emulated second (the 386
at 25 MHz 4.9 M, at 100 MHz 15.8 M), at 4.2 times real time, more
than the overclocked 386 had, because system memory costs the emulator
no bus bookkeeping.

A corpus (2026-11-27): `corpus/omf486.corpus`, One Must Fall on the
486 AT through a fight (2,160 M instructions, twelve states, half of
them in the fight; stretches of 8 M, a third of a second there). The
386 AT's claims between profiles hold on it as written, but `loose`'s
picture: a quarter of its frames differ from `trusting`'s by up to 975
cells (2.3%), where the 386 AT's worst is 310. Its time concession
weighs more here (3 clocks for a crossing access, of two or three an
instruction), and a fight is timed. Which of its two concessions of
time does it was not separated.

## Timing

**There are no measured traces.** The 286's and 386's tables are
fitted to SingleStepTests' cycle traces, as the specification says a
table should be (11.2b). I found no such set for a 486 (a search, not
a proof). So the 486's table would be from Intel's manual, the first
table in this project that is typed in from a datasheet. In its
favour: the 486's pipeline is regular, and its documented counts are
held to be good, where the 386's were not. Against: nothing here can
check it to the clock. It can be checked in the large: period
benchmarks built from free sources (Dhrystone, a memory test, a
3D-rendering loop) against figures published for a DX2-66, to a few
per cent.

What the timing table needs that it does not have:

- **The instruction before.** The address-generation penalty depends
  on what the last instruction wrote. The table has `restarted()` for
  one such fact; this needs a latch the isa keeps (the last
  destination register) or a new query. Small, and it could be left
  out at first at a cost of a few per cent in time.
- **`fetch => cached`** (or the processor component's doing): code
  costs nothing when its line is in the cache, a line fill when it is
  not.

## The cache

In `Cpu486`, the component, not the isa: 128 sets of four tags, the
valid bits, the least-recently-used bits. A hit costs no bus time; a
miss, a burst. Writes go through to the bus.

Its cost to the emulator is the question. Compiled code reaches
ordinary memory directly, and a tag lookup on every access would be
dear. Proposed: the cache is exact in `reference`, `emulate` and
`jit`, and the fast profiles concede it (`concede: cache_time`: every
access is charged as a hit, or as a measured average). The contracts
then say what that costs in pictures and sound, as for the other
concessions.

## The FPU

The largest part, and the one the exemplar may not use: I believe One
Must Fall does no floating point, and have not checked.

- Eight 80-bit registers as a stack, the status, control and tag
  words, some 75 instructions, the transcendentals.
- The language has no float type and should not get the host's: the
  x87 is 80-bit extended with its own rounding and its own
  transcendental results. Arithmetic on a 64-bit significand and a
  15-bit exponent in the description's own integer terms (128-bit
  intermediates, which the compiler has, and which the WebAssembly
  backend today refuses in compiled runs).
- Checking it: no hardware-made vectors found. The host's own x87 is
  the same arithmetic for add, subtract, multiply, divide, square root
  and conversions, and can be a reference by running each case
  natively; the transcendentals differ by maker and need another
  source.

## Stages

Each stage is a machine that existed, and is committed with its
tests:

1. **`isa I486: I386`** in the language, with nothing in it: the 386's
   vectors pass on it.
2. **The 486's instructions and state**, each new instruction checked
   against the host processor, which executes them the same (flags and
   all).
3. **The timing table** from the manual, the bus, and `At486`: a
   486SX2-66 with every access charged as a cache hit. One Must Fall
   plays; its fight goes into the corpus.
4. **The cache**, exact, with its concession.
5. **The FPU**: then it is a DX2.

Stage 3 is where the game is playable, and it is three steps of
moderate size away. Stages 4 and 5 make the machine right.

## Open questions

- Extending against a parameter: is `isa I486: I386` with `override`
  the form wanted?
- A datasheet's table, said to be one, with benchmarks as the check:
  acceptable where there are no traces?
- The FPU last, so that stage 3 is a 486SX2: or is the FPU wanted
  before the machine is used?
- CPUID: a stepping with it or without?
- The BIOS: the Bochs BIOS boots the overclocked 386, and should a
  486; a period 486 BIOS would be a non-free ROM kept outside the
  repository, as the others are.
