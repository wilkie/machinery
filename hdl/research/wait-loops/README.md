# Wait loops: skipping the rounds that only wait

2026-11-26. A design note and a draft of the specification's text, for
review before anything is built. The measurements and the first attempt
are in `../../bench/CHRONICLE.md` (2026-11-26) and
`../../bench/experiments/2026-11-26-wait-loops-skipped.patch`.

## What came of it (2026-11-25)

Built as below, and kept: SPEC 8.3c (`steady`) and 12 (`concede:
waits`); the chronicle's entry of the same date has the figures. Over
the corpus `loose` went from 105.7 host instructions a guest
instruction to 97.6 in Lemmings and from 113.4 to 108.6 in Jetpack.
Where this note was wrong or silent:

- **It is not exact under exact timing**, so it is a concession of its
  own (`waits`, made by `loose`) and not part of `repeat: bulk`: with
  it `blocks` no longer kept its picture and FM claims of `jit` in one
  stretch of Jetpack. Two rounds of equal time do not show that every
  round takes it (a port access waits on the bus's clock).
- **No field had to be let off** coming round the same (W4): the
  rounds' other writes are constants or written before they are read.
- **The analysis must not depend on the backend.** Reading a local
  gives back the value set, by Cranelift, and a new one by the
  WebAssembly writer; a note kept by value then differed, the mask
  with it, and the corpus under Node in 9 stretches of 36. A local's
  note is now the local's, by either.
- **It is on only for runs of eight steps or fewer**, and only in a
  build that concedes `waits`: followed for every run it more than
  doubled the time to build one.
- A step's fetch and its boundary (where an interrupt is taken, the
  step leaving) are its keeping, not a round's doing: marked so.
- **W4 as written here was not sound** for a field written from the
  value read and from its own old value (`add bl, al`): its bits went
  into the mask and the run was taken for a wait. Now every value
  carries which of the fields read first it was made from, and a
  field read first and written must be made of none the round writes
  (2026-11-26). None of the eight loops was such a one.
- Step 4, a loop on direct memory alone, is built (2026-11-26): one
  such run in the three games (six steps of One Must Fall, registers
  only), and no gain: their short loops write memory, repeat, or
  count down.
- Left: other devices' status ports, and One Must Fall, which has no
  such loops, 1.5% dearer under `loose` for the analysis of its short
  runs.

## The problem, in numbers

Two of the three games spend a sixth of their instructions waiting on
the VGA's Input Status 1 (port 3DAh), in loops of three instructions:

```
in   al, dx          ; the status
test al, 8           ; or: test al, bl
jz   back            ; or jnz
```

| in play, 300 M to 600 M instructions | reads of 3DAh | other port reads |
|---|---|---|
| Lemmings | 16.9 M | none to speak of |
| Jetpack | 14.9 M | 5.4 M of the PIT's count |
| One Must Fall | under 1 M in all | |

Every compiled run that reads a port and goes round on it has this
shape: one in Lemmings, seven in Jetpack. A status read costs some 180
host instructions through the model's layers (the processor's bus, the
AT bus, the VGA caught up, its status), and the round some 300: by
estimate 15 to 20% of each game's host instructions. DOSBox runs these
loops too, at some 60 a round.

Making the read cheaper was looked at and left: its cost is the layers
of the board as described, each already trimmed.

## The idea

While such a loop goes round, nothing happens but time passing: the
port answers the same, the branch goes the same way, and what the round
writes it writes again the next round. If the device can say how long
the bits the loop looks at will stay as they are, the rounds until then
need not be made: they are counted, the time they would have taken is
added, and the loop goes on a round or two before the change, to see it
as it would have.

This is what a kernel does for a repeated string instruction (SPEC
11.2), for a loop of instructions.

## What the first attempt taught

A first form (the whole byte; the registers compared round to round)
found the rounds: 70% of Lemmings' were skipped. It cost more than it
saved, for three reasons that shape this design:

1. **By the whole byte a skip is five or six rounds.** The display bit
   changes twice a scanline. A loop waiting for vertical retrace looks
   at bit 3 alone, which holds for most of a frame: by the bits it
   tests, one skip is thousands of rounds. The gain is in the mask.
2. **The hint was worked out at every read**, some 150 host
   instructions each, whether or not anything waited. It must be
   worked out only when a wait asks.
3. **Comparing the machine round to round is dear** (the register
   block holds the TLB), and comparing what the round wrote is 26 to
   37 fields, nearly all of them constants of its steps. What is the
   same every round should be shown when the run is compiled, not
   checked as it runs.

## The description's side

### `steady` (draft for SPEC 8, after `memo fn`)

```
/// Input Status 1.
if r == 0x3DA {
    steady(0x01, display_holds());
    steady(0x08, retrace_holds());
    steady(0xF6, 0x7FFFFFFF);
    return status();
}
```

> `steady(mask, n)` in a component's model, while it answers a read:
> the bits `mask` of the value this read returns stay as they are for
> `n` more ticks of the component's clock, if nothing writes to the
> component meanwhile. With more than one clock, `steady(mask, n,
> clock)` names the `clock`th `on tick`. Several may be said of one
> read, of different bits; bits of which nothing is said are not known
> to hold.
>
> It is a hint. The reference machine and every profile that does not
> ask ignore it, and a model without it is as right as one with it. Its
> arguments are worked out only when something asks (so they may be
> calls that cost), and never change what the model does: they must be
> pure. What it says must be true of the model: a read made at any
> time within the `n` ticks, with no write between, returns those bits
> as this one did. `machine conform` checks a profile that uses it
> against one that does not, as it checks any profile.

Notes on the form:

- **Said during the read, by the device.** Nothing has to know which
  port reaches which device: the read goes by the board's buses as it
  always does, and the device that answers says what it knows. A
  device that says nothing is never skipped.
- **Lazy.** The generated call is `if ctx.steady_asked() { ... }`: a
  flag's test at a read when no wait asks. A wait that finds itself
  going round the same asks once; the next read answers.
- **By the device's own time.** `n` counts from where the device is.
  Under `devices: lazy(<t>)` a device may be up to `<t>` behind when
  it answers; the system takes `<t>` off what it says, so the hint is
  never longer than the truth.

### Which profiles (draft for SPEC 12, with `repeat: bulk`)

> With `repeat: bulk`, a compiled run that only waits (below) counts
> the rounds it need not make.

It makes the trade `repeat: bulk` makes (the rounds not made take what
a measured one took), so it goes with that setting, in `blocks` and the
profiles after it. A separate key (`waits: skip`) would let a profile
have kernels without it; I see no use for that yet.

## The emitter's side

All of this is in `machine-jit` (`Em`), over the backend trait: it is
the same for Cranelift and WebAssembly, and knows nothing of the 386.

### What makes a run a wait

A run that goes round on itself (`loop_back`), for which the emitter
shows, as it builds the round:

- **W1. One read, nothing else.** One call of a bus read's shim, whose
  result is the value `v`; no other bus access, no store to a memory
  space, no call that may change the machine on the way that goes
  round. (Ways out, cold, may do anything: they leave.)
- **W2. `v` reaches what matters only through some of its bits.** For
  every value computed from `v` the emitter keeps which bits of `v`
  can change it (below). The bits that matter, `M`, are those of the
  condition for going round, and of every field the round writes from
  `v` unless W3 lets it off.
- **W3. What the round writes from `v` and does not read back.** A
  field (or the bits of it) written from `v` whose old value the round
  does not read before writing it (it is dead at the loop's head: AL
  here, written by `in` before `test` reads it) does not count toward
  `M`: its value when the loop is left is the last round's, which is
  made.
- **W4. The rest comes round the same.** Every other field the round
  writes, if the round reads it before writing it, is written back a
  constant the loop's head already knows it to be (the plan's
  constants, as a run going round is built now). A run with a field
  that is neither is not a wait.

Then: the machine at the loop's head is the same every round, but for
time and for fields nothing reads; the round is a function of `v`; and
it goes round, writing the same, whenever `v & M` is what it was.

### Which bits matter (W2)

A small note on each value made from `v`:

| value | bits of `v` that can change it |
|---|---|
| `v` itself, widened or narrowed | its own, bit for bit |
| `x & k`, `k` a constant | those of `x` that `k` keeps |
| `x & y`, `y` not from `v` | those of `x`, and at run time `y` keeps of them (`test al, bl`: `y` is passed to the helper) |
| `x \| k`, `x ^ k`, `!x`, a shift by a constant | those of `x`, moved as the bits move |
| anything else of values from `v` (a comparison, a sum, a select) | all that can change any operand |

So `test al, 8; jz` gives `M = 8`, and `test al, bl` gives `M = bl` as
it is when the loop runs. A value from `v` that reaches anything the
emitter does not follow (an argument of a call, a store made
directly) puts all its bits in `M`.

### What is dead at the head (W3, W4)

As the round is built the emitter notes, for each field and range of
bits, whether its first use in the round is a read or a write. It
already knows every write (what the code owes) and every read (a
field asked for that the code does not hold); the note is a set of
ranges, cleared at the loop's head.

## As it runs

Where a wait goes round, it calls a helper (a call that reads none of
the machine's fields the code holds, so nothing is stored for it):

1. If this round began where the last ended (the same run, the steps
   made in between its own) and took the time the round before took,
   the round's time `T` is known.
2. It takes what the device said of the read's bits `M`. Nothing said:
   it asks (the flag), and the next read answers. A run whose asking
   is never answered, or whose holds are always shorter than a round,
   stops asking for a while.
3. The rounds that fit before the bits may change, before the devices'
   deadline, and within the steps allowed, less one: `k`. The code
   counts `k` rounds' steps as made and adds `k T` to the time, as a
   kernel's batch does.
4. The loop goes on: the next read is made, still before the change.

A round costs the call and a few comparisons more than now (some 25
host instructions of 300); a skip costs one round asked and one
answered.

## Exactness

- **What the machine does** is unchanged: by W1 to W4 the rounds not
  made would have written what the last made round wrote, and the loop
  leaves by a round that is made.
- **The steps made** count the rounds not made.
- **The time** is exact if every round takes what the measured ones
  took. A round ends in a taken branch, which empties the prefetch, so
  rounds of the same instructions do take the same; the helper asks for
  two rounds in a row of equal time before it trusts `T`. That is an
  argument, not a proof by the generator, which is why it goes with
  `repeat: bulk` and not with `jit`.
- **Devices** see no access they would have seen (the reads not made)
  at the times they would have. A device whose read has an effect must
  not say `steady` of it (Input Status 1's read resets the attribute
  flip-flop, each time to the same state: it may).
- **Interrupts and deadlines** are where they were: a skip ends before
  the devices' deadline, and an edge waiting stops it.

## What it should be worth

| | rounds now | with the mask |
|---|---|---|
| a wait for vertical retrace (bit 3) | some 3,000 a frame | a few: one skip to the retrace's line |
| a wait for the display's end (bit 0) | some 6 a half-line | 3 or 4: a round to measure, one to ask, a skip |

By estimate most of the 15 to 20% in Lemmings and Jetpack; nothing in
One Must Fall. Under Node the same, by more (the read is dearer
there).

## Steps

1. **The emitter's analysis, saying what it finds and changing
   nothing**: the notes on values, the reads and writes of a round,
   `MACHINE_JIT_STATS` listing each wait and its `M`. Checked: it
   finds the eight loops, with the masks their `test`s have. Unit
   tests in `machine-jit` for the table above and for W3 and W4.
2. **`steady`**: the builtin (sema, the generator's lazy call, SPEC
   8), the record of what was said (`machine-runtime`), the VGA's
   three sayings. Checked: the hint against the model, by a test that
   reads the port tick by tick through the frame.
3. **The helper and the skip**, under `repeat: bulk`. Measured by the
   corpus benchmark; the six profiles' contracts; the corpus under
   Node.
4. Later, each its own step: a loop that reads direct memory alone
   (a flag an interrupt handler sets) waits until the devices'
   deadline, with no hint at all; other devices' status ports (the
   keyboard controller, the disk controllers, the Sound Blaster).

## What I am not sure of

- **How often W4 fails** in real loops for a field that is neither
  dead nor a constant (the pc and the decode state are constants; the
  flags are written before they are read). If it is common the few
  such fields can be compared as the loop runs; the design has room
  for it but I would rather not build it unasked.
- **Whether two equal rounds are enough** to trust `T` under exact
  timing, or whether this should be its own concession and not part of
  `repeat: bulk`.
- **Loops of more than one run** (a call in the round, a branch that
  ends a run mid-loop): not waits, by this. None of the eight is one.

## Questions for review

1. `steady(mask, n)` said by the device during the read, its arguments
   worked out only when asked: is that the form you want, or would you
   rather a declared fn beside the read?
2. With `repeat: bulk`, or a key of its own?
3. Step 1 changes nothing and takes the risk out of the rest: shall I
   start there?
