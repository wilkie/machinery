# A first tier: what could run code before it is worth compiling

2026-11-20. A design note, for discussion before anything is built.
The figures are in `../../bench/CHRONICLE.md` (2026-11-20 entries);
the comparison with DOSBox is `../versus-dosbox/README.md`.

## The problem, in numbers

There are two ways a guest instruction runs under the JIT core:

| | host instructions a guest instruction | cost to make |
|---|---|---|
| replayed by the interpreter | some 410 | nothing |
| compiled | some 45 | some 30 M host instructions a run |

A run is compiled after 16,384 entries, and the sweep says that is
about right for a compile at this price (it pays after some 3,000
entries). So everything entered less often is replayed: 2.2 to 3.4% of
the games' steps, an eighth of their host instructions. DOSBox has no
such gap: it translates a block of at most 32 instructions when it
first runs and never interprets.

Three things tried and measured, none of which closes it:

- **Compiling sooner** costs more than it saves below 4,096 entries.
- **A replay loop that takes the profile's concessions** (the boundary
  at a run's first step, the devices when it leaves): 1 to 2%. Kept.
- **A tier of calls** (each step a call of its instruction's fused step
  fn): a step costs what a replayed one does (395 to 440), and the
  compile is still 1.9 M host instructions through Cranelift. Not built.

And the interpreter's step itself is flat by line: `finish` in line
gave 3% of a step; some 20 to 30 host instructions more are there in
small pieces.

## Where a step's 410 host instructions are

One Must Fall, `loose`, nothing compiled, by source line:

| | host instructions a step |
|---|---|
| the instruction's own fns, its flags, its memory accesses | some 190 |
| effective address | 23 |
| the replay loop: the run checked, the step's state set and restored, the fetch charged, the step retired | 143 |
| dispatch on the instruction (`run_instr`) | 21 |
| `finish` (now in line) | 21 |
| the single-step path's fetch (`trace_go`) | 20 |

So about half a step is the instruction and half is making it a step.
The fused step fn has both halves, which is why calling them in a row
gained nothing.

## Where a compile's 30 M host instructions are

`loose`, One Must Fall, 72 compiles (`MACHINE_JIT_STATS`): a run is 10
steps, 2,087 IR instructions (202 a guest instruction) and 9,275 bytes
of host code (898 a guest instruction, most of it ways out that seldom
run); 8.4 ms a run, of which:

| | share |
|---|---|
| building the IR (the lowering driving `Em`: what the code owes and knows, trials of inlining) | 52% |
| our passes over it (`sink`: prune, dead code, cold blocks) | 13% |
| Cranelift (instruction selection, register allocation, emission) | 35% |

**Half of a compile is ours, before Cranelift sees anything.** A
cheaper backend under the same emitter can take at most a third off.

## Options

### A. A lean step: the interpreter's instruction without the interpreter's step

Keep the instruction's own fns (the 190 and the 23), and replace the
half that makes it a step with what can be worked out once, when the
run is recorded: the decode state as fields of the recorded step read
where needed (not set and restored around each instruction), the
fetch's time as a number in the step (the JIT core already asks the
board for it when it compiles: `jit_fetch_time`), the step retired by
adding its cycles. Nothing is compiled: a run is an array of records
and the loop over them.

- For: no compile cost, so it applies from a run's second entry, to
  all of the eighth. If the step half goes from some 200 to some 50,
  a replayed step is some 260 for 410: about 4% of each game.
- Against: the instruction's fns read the decode latches as machine
  state; either they keep doing so (the state is still restored, and
  less is saved) or the generator makes a second form of them. Timing
  must come out the same as the interpreter's, or the profiles that
  claim equal time lose the claim.
- **Measured** (2026-11-20, copies of the generated crate, by hand;
  One Must Fall, `loose`, nothing compiled, 160 s to 170 s): the
  resets the recorded step's values replace taken out of the prologue
  within a run: 408 host instructions a step to 401, the memory at
  the end the same. And the fetch charged at a run's first step only
  (not exact: time runs short, the guest's rate 5.42 to 5.49 M/s):
  383. So what can be worked out once is worth 25 of a step's 408,
  6%: under a percent of a game. **The ceiling is low.** The step
  half is not state set and restored around the instruction; it is
  the run checked, the latches the instruction's fns read, the step
  retired, the loop: each a few host instructions, none to spare.

### B. A quick mode of the emitter we have

The lowering as it is, with what makes building the IR dear turned
off for a first tier: no trials of inlining (a fn is called), no
second build, fewer passes. Cranelift as now.

- For: the least new code; the same lowering, so the same exactness.
- Against: if building halves and the passes go, a compile is perhaps
  12 M host instructions for 30 M, and the code is slower than now.
  The threshold could come down to some 6,000. A percent or two.

### C. Another backend under the emitter

`Em` over a trait, with a one-pass x86-64 writer (values in slots, a
few registers cached) beside Cranelift.

- For: the seam the WebAssembly backend needs anyway
  (`../wasm-jit/README.md`); a third of a compile goes.
- Against: by the table above it cannot make a compile cheap by
  itself: the half that is ours stays.

### D. A translator of its own, as DOSBox's

A second lowering: an instruction straight to host code, helpers
called for what is not simple, no IR. Tens of thousands of host
instructions a run, so a run is translated when first entered.

- For: the whole of the eighth, and the one technique DOSBox has that
  we have nothing like.
- Against: the largest by far; a second description-to-code path to
  keep exact, or to keep honestly inexact under a profile; x86-64
  only until it is written again for WebAssembly.

## What I would do

A was to be measured before it was built, being the only one whose
cost is nothing a run. It is measured, and its ceiling is under a
percent: not built.

That leaves the eighth to D, or to be lived with. Of what is cheap:
C when the WebAssembly backend is started, for its own sake, with B
folded into it as a setting of the emitter (a percent or two between
them, from a lower threshold). D is the one that reaches all of it,
and is a project of its own: to be weighed against the WebAssembly
backend, which needs much of the same work (an emitter that is not
Cranelift) and could share it if the first tier's emitter is written
over the same seam.

## What is not known

- How much of a replayed step's 143 can go while the time stays the
  interpreter's (the fetch's charge depends on what the prefetch
  holds; the JIT core takes it from the board for a run, which may do
  for a record too).
- Whether the eighth is the same over the five-minute windows (the
  counts there were not taken; over a longer window less code is new).
- What share of replayed steps is in runs entered a few hundred to a
  few thousand times (where B or C would move the threshold) against
  runs entered a few times (which only A or D reaches).
