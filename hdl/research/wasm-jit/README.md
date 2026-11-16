# A JIT core for WebAssembly

The generated crates are meant to run in a browser too (SPEC.md section
15: `wasm32` with TypeScript bindings). The interpreter and the trace
core compile to wasm as they are. The JIT core does not: it makes host
code with Cranelift, and a wasm module can neither run Cranelift's output
nor write code into its own memory. This note says what a JIT core for
that target can be, what of `machine-jit` it can keep, and in what order
to build it.

Nothing here is measured. Where it leans on what browsers do, that is
from their documentation and from v86's and QEMU's wasm ports as read in
November 2026, and is marked.

## What the target allows

- Code is a module. New code is a new `WebAssembly.Module`, compiled by
  the browser and instantiated with imports (the machine's memory, a
  shared function table, the shims). A function of it becomes callable
  from the rest by putting it in the table (`table.set`), called with
  `call_indirect`. Nothing is patched in place.
- Compiling is the browser's: a baseline compiler at once, an optimising
  one later, in the background, for functions that stay hot. So the
  register allocator, which is a third of a compile here (CHRONICLE
  2026-11-15), is not ours to run, and tiering is free. (Browsers:
  V8's Liftoff then TurboFan, SpiderMonkey's baseline then Ion.)
- Control flow is structured: blocks, loops, `br`, `br_if`, `br_table`.
  No jump to an arbitrary label.
- Integers are 32 and 64 bits. No 128-bit type, no overflow flags.
- A module costs something to make whatever is in it (a compile request,
  an instance, table writes): more than a function does. On the main
  thread a synchronous compile of more than a few kilobytes is refused
  by some browsers; in a worker it is not. (To check per browser.)
- Tail calls (`return_call`, `return_call_indirect`) exist in current
  Chrome and Firefox; Safari's support is recent. (To check.)
- A page that makes modules at run time needs a content security policy
  that allows it (`wasm-unsafe-eval`).

## Prior art

- **v86** (x86 in the browser): the emulator is Rust compiled to wasm;
  hot code is found by counting entries to basic blocks; a region of
  blocks is written out as one wasm function whose body is a loop over a
  `br_table` on a block index (so any block can follow any other without
  leaving the function); the module is compiled asynchronously and its
  function put in a table indexed from a cache keyed by address and
  state flags. Until it is there the interpreter runs. Self-modifying
  code is caught by marking pages that hold compiled code.
- **QEMU's wasm backend** (`tcg/wasm`, in emscripten builds): each
  translation block's TCG ops are also written as wasm; blocks run in
  the TCG interpreter until counted hot, then a module is instantiated
  for them.
- **Copy-and-patch** and template JITs do not apply: they copy host
  code.

Both make the same choices the target forces: interpret first, compile
in the background in batches, enter through a table.

## What we have that carries over

`machine-jit`'s emitter (`Em`) is driven by the generated lowering
(`jx_`, `jf_`, `jk_`, `junit_`, `jit_emit_step`) through some eighty
methods: values and operations (`op`, `cast`, `select`, `not`, `count`),
the machine's fields (`read`, `write`, `load`, `store`, `assume`, with
stores deferred and constants tracked), locals, structured control
(`if_`, `if_val`, `cold`, `place_switch`, regions with `ret`), ways out
(`exit`, `exit_if`, `raise_or`), calls to shims, the run's loop
(`loop_back`) and a step's own (`repeat_head`, `repeat_tail`), and
trials of inlining (`try_inline`).

None of that interface names Cranelift. What does is inside `Em`: some
300 uses of the function builder. The knowledge the emitter keeps (what
is known, what is owed, the bits written, the clock) is independent of
what it emits to.

The control flow the lowering asks for is already structured. An `if_`
is two arms and a join; a way out is a forward jump to the function's
end; `loop_back` is one back-edge to the first step; `repeat_head` a
loop within a step; entries past the first are a switch at the top.
That is `block`/`loop`/`br_if`/`br_table` with no relooping needed:
the run is `loop { block*N { br_table on entry } step0 ... stepN }`
with exits as `br` to an outer block.

## The design

**A backend under `Em`.** The emitter's uses of the builder go behind a
small trait: make a value (constant, operation, load), store, make a
block, branch, call, define and use a variable, pass values to a join.
Two implementations: Cranelift's builder as now, and a wasm writer.
The lowering, the trace core and the dispatcher do not change.

**The wasm writer.** Values are wasm locals (one a value, the browser's
compiler coalesces them; a later pass can reuse locals whose values are
dead to keep the count down). A join's parameters are locals assigned in
each arm. Cold code moves nowhere (the browser lays code out); `sink`'s
moving of values into cold paths is worth keeping, as a pass over our
own instruction list rather than Cranelift's, since a baseline compiler
will not do it. A trial of inlining that fails is the byte buffer cut
back to where it began, and its locals forgotten: `prune` is not needed.

**Time.** The machine's time is 128 bits. The JIT core already keeps a
run's time as a 64-bit count of the processor's cycles where the board
allows (`jit_cyc`, `Em::tick`, `late`), settling to 128 bits at the ways
out. Under wasm that is the only form: a run compiles only when its
board gives it a cycle clock, and the settling is a shim (an import)
rather than emitted arithmetic.

**The machine.** The compiled function takes the machine's address in
linear memory and loads and stores at the same `offset_of!` offsets, now
of the `wasm32` layout. Pointers to the board's memories (`jit_ptrs`)
are addresses in the same linear memory.

**Shims.** The `extern "C"` shims the code calls (bus accesses, outlined
fns, `jit_code_c`, the faults) are functions of the emulator's own
module. They are reached through the shared table by index, fixed when
the emulator starts.

**Modules and batches.** A run is recorded and counted as now. When
runs become hot they are queued; a batch (so many runs, or so many
bytes) is written as one module, one function a run, and handed to the
host to compile: the generated crate exports "here is a module's bytes
and the table slots its functions go in", and the TypeScript side
compiles (in a worker, off the emulation's thread, where the page has
one) and sets the slots. The run's `code` is its slot once the host
says it is there; until then it is replayed. This is the one place the
JIT core becomes asynchronous: `jit_compile` asks, and a later
`jit_installed(slot)` from the host answers.

**Leaving and following.** As now a run returns the steps it made and
the dispatcher finds the next. With tail calls a run can go to the next
run's slot directly where its link holds; that is the chaining the
native core does not have either, and can come later for both.

**Dropping code.** A run replaced or stale has its slot cleared and
reused; the module is collected when none of its functions is in the
table. The engine's `LIMIT` (clear everything) becomes clearing the
table.

**Exactness.** The lowering is the same and the emitter's decisions the
same, so `jit` under wasm keeps what `jit` keeps natively. The corpus
runs under Node as it runs natively (`machine conform` builds the crate
for `wasm32` and drives the harness through a small Node runner): the
contracts are the test.

## What is not known

- What a module costs to make, per browser, and so the batch size and
  whether `HOT` can come down (the baseline compiler should make a
  compile several times cheaper than Cranelift's is here, which is the
  point; it has not been measured).
- How fast the baseline tier's code is against Cranelift's quick tier,
  and how soon the optimising tier takes over.
- Whether a run's hundreds of locals trouble the baseline compilers (a
  limit of 50,000 locals a function is far off; their compile time in
  locals is not known).
- 64-bit arithmetic on 32-bit hosts is not a concern (wasm has i64); the
  128-bit multiplies in the time's settling are, hence the shim.

## Order of work

1. **The backend trait**, with Cranelift behind it and nothing else
   changed: the corpus's figures and end states the same. This is the
   bulk of the risk and pays natively too (it is what a cheaper native
   first tier would also need).
2. **A wasm writer for straight-line runs** (no loop, no repeat), run
   under Node against the interpreter on the corpus's first states:
   exactness first, on a harness that compiles synchronously.
3. **Loops, repeats, later entries**; then batches and the asynchronous
   install; then the TypeScript side and a page.
4. **Measure**: a module's cost, the tiers' speeds, and `HOT` again.
5. Tail-called links, for both backends.
