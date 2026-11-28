# Performance chronicle

Every approach tried to make the emulators faster, kept or not, with what
it was measured on, what it did, and where its code is. An approach that
did not pay is recorded as carefully as one that did: what was learned,
and a patch that applies again (`experiments/`), so it can be tried again
when what made it fail changes.

## How we measure

- **Host instructions, not wall time.** `perf stat -e instructions:u`
  counts are stable to about 1%; wall time moves ±15% on this host (WSL2,
  shared). `perfbin.py` finds a perf that runs.
- **Interpreter and compiler micro-benchmarks** (`i386/chk.asm`,
  `mix.asm`, `snd.asm`): `bench_compare` in `targets/i386/at386_test.rs`
  counts between the program's markers; host instructions are N passes
  less 0 (startup and boot cancel), over the guest instructions.
- **Games** (`i386/compare_games.py`): host instructions an emulated
  second over a window where the game does the same thing on every tool
  (screenshots checked at the window's ends), drawing every frame and none,
  medians of 3; the same windows run in DOSBox at matched cycles.
- **Where it goes** (`i386/profile_game.py`): a game's window by category
  (compiled code, the JIT's glue, the interpreter, buses, devices, the
  VGA, sound, compiling), per guest instruction.
- **Exactness** before any number: the exact profiles (`emulate`, `trace`,
  `jit`) end alike (frame, memory hash, time) at a fixed instruction count
  (`PLAY_STEPS`); the concession profiles (`blocks`, `quantum`) are not
  exact, and are compared with themselves only for speed.
- **Host:** Ryzen 9 3950X, WSL2, Ubuntu; load noted where it mattered.

## Recording an approach

Add a row to the index, and for anything from 2026-11-10 on an entry
below: the idea, the change, the measurements (before and after, on what,
how), exactness, the outcome (kept, not kept, superseded), and the code: a
commit when kept; when not, `experiments/<date>-<name>.patch`, made with
`git diff` from the repository's root and applying (`git apply`) on the
commit named in its entry. Older approaches' details are in
`i386/README.md`, under the date given.

## Standing figures

Micro-benchmarks (guest MIPS, `run.py`, medians; `trace` host instructions
a guest instruction on chk where measured):

| date | chk `trace` | chk `jit` | mix `jit` | chk `blocks` | mix `blocks` | notes |
|---|---|---|---|---|---|---|
| 2026-11-04 | 30 MIPS | 56 | 45 | | | first comparison |
| 2026-11-07 | | 144 | 84 | 206 | 92 | concessions profiles |
| 2026-11-07, late | 31 | 192 | 102 | 389 | 161 | |
| 2026-11-08 | 31 | 212 | 134 | 414 | 345 | string kernels |
| 2026-11-08, late | 31 | 261 | 178 | 609 | 455 | compile cost; DOSBox dynamic 273 / 327 |
| 2026-11-09 | 412.5 → 377.8 a guest instr | | | | | replay loop |
| 2026-11-10 | 391.5 a guest instr | | | | | A20 gate in direct memory (exactness) |

Games (host instructions an emulated second, `blocks`, drawing none;
`compare_games.py` or the same windows singly):

| date | commit | Lemmings | Jetpack | One Must Fall | notes |
|---|---|---|---|---|---|
| 2026-11-09 | b8b8d64 | 0.80 G | 1.23 G | 0.77 G | first table (DOSBox dynamic, whole: 0.39 / 0.35 / 0.33 G) |
| 2026-11-10 | c92b448 | 0.81 G | 1.21 G | 0.79 G | DOS=HIGH disks, A20 gate |
| 2026-11-10 | ed27d7f | 0.80 G | 1.18 G | 0.74 G | the harness's stop test |
| 2026-11-10 | 857c893 | 0.77 G | 1.17 G | 0.69 G | the VGA's beam, runs back before their start |
| 2026-11-10 | e543fc9 | 0.69 G | 1.11 G | 0.69 G | lazy catch-up, the chunky copy, flattening |
| 2026-11-11 | 1e7a6e8 | 0.61 G | 1.03 G | 0.69 G | flattening at the processor, deadlines kept after status reads (`lazy`: 0.46 / 1.01 / 0.68 G) |
| 2026-11-11 | 06d506d | 0.57 G | 0.78 G | 0.65 G | the string element inlined, the access shims, code writes by the byte (`lazy`: 0.42 / 0.76 / 0.64 G) |

Against DOSBox 0.74-3 (`compare_games.py --profiles lazy,blocks,jit
--reps 1`, 2026-11-12, 8f56d8c; DOSBox at cycles matched to our guest
instructions an emulated second), host instructions a guest instruction
outside drawing, and an emulated second drawing every frame:

| | Lemmings | Jetpack | One Must Fall |
|---|---|---|---|
| ours `lazy` | 159; 1.37 G | 206; 1.19 G | 119; 0.91 G |
| ours `blocks` | 218; 1.52 G | 212; 1.22 G | 121; 0.94 G |
| ours `jit` (exact) | 245; 1.59 G | 274; 1.43 G | 201; 1.37 G |
| DOSBox normal | 116; 0.53 G | 113; 0.53 G | 105; 0.69 G |
| DOSBox dynamic | 63; 0.39 G | 59; 0.35 G | 36; 0.33 G |

Drawing every frame costs ours 0.95 / 0.50 / 0.27 G an emulated second,
DOSBox 0.22 / 0.15 / 0.13 G.

## Index

| date | area | approach | measured effect | outcome | record |
|---|---|---|---|---|---|
| 2026-11-04 | JIT | speculation on mode registers, branch joins, wider direct memory | (with the next rows) chk `jit` 56 → 113 MIPS by 11-05 | kept | 61cce3f |
| 2026-11-04 | JIT | trial inlining of large fns under a budget | a folded real-mode read still ~380 host instructions | kept, off by default (budget 0) | 61cce3f |
| 2026-11-04–06 | JIT | no stores at the gate; joins carry fields; runs go round; outlined calls keep what they leave; one inline access for a memory's ranges; reads inlined; branches learn what they test | chk `jit` → 113 MIPS | kept | 6572606 … 1eed22d |
| 2026-11-06 | profiles | concessions: `events: block`, `sync: block`, `sync: quantum` | chk 144 (`jit`) → 206 (`blocks`) MIPS | kept | 1bef730, ec5de33 |
| 2026-11-07 | JIT | `repeat: bulk`: REP string instructions through kernels | mix `blocks` 156 → 134 G | kept | 394d1e5 … b332e63 |
| 2026-11-07 | JIT | runs entered at their first step only; peeled going round | mix 134 → 107 G, chk 76 → 56 G | kept | d598c31 |
| 2026-11-07 | machine-jit | `sink`: values for the way out made there | mix 107 → 96 G, chk 56 → 55 G | kept | fdad7f7 |
| 2026-11-07 | machine-jit | time in the processor's cycles in a register | mix 96 → 87 G, chk 55 → 39 G | kept | 0158e40 |
| 2026-11-08 | trace core | runs follow taken jumps, calls, returns in their page | mix 87 → 71 G | kept | 69816a5 |
| 2026-11-08 | JIT | kernels on a direct memory as a block | mix 71 → 57 G | kept | bc303e5 |
| 2026-11-08 | memo | a `memo fn` call with no write since skipped unlooked | mix 57 → 54 G, chk 39 → 37 G | kept | 49643be |
| 2026-11-08 | JIT | `repeat: bulk` without a count, batches to the next device | mix 54 → 45 G | kept | 91c326c |
| 2026-11-08 | `quantum` | `repeat: bulk` under `quantum` | mix 96 → 48 G | kept | 29ea974 |
| 2026-11-08 | trace core | a write to code costs its 128-byte block's runs only | snd (count beside its handler) `jit` 594 → 92.8 G | kept | 0bd1394 |
| 2026-11-08 | compile | less IR a step (joins define only what differs; one clock settle); compile at 4096 entries | 2700 → 1900 IR a step; chk `jit` 79.8 → 72.3 G; boot 53.6 → 30.2 G | kept | ab215eb |
| 2026-11-08 | compile | a lazy budget recompute | chk regression | not kept (no patch); replaced by `call_leaving` | README 11-08 |
| 2026-11-08 | compile | `call_leaving`: no budget recompute before an exit | boot 53.7 → 47.8 G at 64 entries | kept | 6f3f1d1 |
| 2026-11-08 | compile | Cranelift's single-pass register allocator | compiles 40% faster, code 2x slower | not kept (no patch) | README 11-08 |
| 2026-11-08 | compile | IR constants folded by the emitter | no change (Cranelift resolves them only once sealed) | not kept (no patch) | README 11-08 |
| 2026-11-08 | compile | Cranelift `opt_level=speed` | `blocks` chk, mix −6–8% | kept (then at the second tier) | 6f3f1d1 |
| 2026-11-08 | JIT | a guarded-shift lowering | no gain | not kept (no patch) | |
| 2026-11-08 | interpreter | dropping the step's `last` store | −13 host instructions a guest instruction | measured only, not made | |
| 2026-11-09 | VGA | renderer: a line's 16 colours once, 8-dot loop, memo ranges by 64 KB | Lemmings 382.7 → 201.8 G | kept | 0b8eb05 |
| 2026-11-09 | VGA | drawing is output alone; `draw_every` | Lemmings 189 G every frame, 106 G none | kept (a host knob) | 9d1d18e |
| 2026-11-09 | JIT | tiers: quick at 16384 entries, optimised past 1 M steps a step | Lemmings undrawn 106.3 → 94.6 G | kept | c473c49 |
| 2026-11-09 | trace core | 16384 run slots (from 4096) | Lemmings 94.6 → 91.9 G | kept | 2e31bc7 |
| 2026-11-09 | trace core | the replay loop | chk `trace` 412.5 → 377.8 a guest instr; Lemmings ~1% | kept | 6854627 |
| 2026-11-10 | exactness | the A20 gate in direct memory (an address hook, keyed runs) | chk `trace` 377.9 → 391.5 (first version 393.2); compiled code unchanged | kept (correctness) | c92b448 |
| 2026-11-10 | harness | `play_disk` stops on integer time | Jetpack's window −2.5% (a measuring cost) | kept | ed27d7f |
| 2026-11-10 | VGA | the beam's line end kept: a move within a line an add | Lemmings −3.7% | kept | b95fa93 |
| 2026-11-10 | trace core | runs go on back before their start, in their page | One Must Fall −6.6%, Lemmings −0.6%, Jetpack 0 | kept | 857c893 |
| 2026-11-10 | JIT | the next compiled run entered from `jit_burst` | Jetpack +3% | not kept | experiments/2026-11-10-chain-in-jit-burst.patch |
| 2026-11-10 | trace core | four links a run, the last found first | Jetpack +3% | not kept | experiments/2026-11-10-four-links.patch |
| 2026-11-10 | JIT | compiled runs chained in compiled code | 8% of hops chain; Jetpack +5%, One Must Fall +2.4% | not kept, to retry | experiments/2026-11-10-chain-in-compiled-code.patch |
| 2026-11-10 | trace core | links checked by value (what maps the pc to its address), not an address epoch | Jetpack −2.9%, One Must Fall +1.2%, Lemmings +0.3% | not kept (mixed) | experiments/2026-11-10-value-checked-links.patch |
| 2026-11-10 | JIT | chaining in compiled code, with value-checked links | 40% of hops chain; Jetpack +4%, One Must Fall +3.4%, Lemmings +1% (against value links alone) | not kept | experiments/2026-11-10-chain-with-value-links.patch |
| 2026-11-10 | devices | a catch-up skips a clock whose tick last said nothing pending (the VGA's idle dot clock) | Lemmings 0.768 → 0.772 G (none) | not kept (sized in a generated crate) | entry below |
| 2026-11-10 | devices | the board's sync gate inline, the catch-ups and deadline rescan out of line | Jetpack −1.4%, One Must Fall −0.9%, Lemmings 0 | kept | (this entry's commit) |
| 2026-11-10 | JIT | the direct memories' pointers fetched once, not at each entry | Jetpack, One Must Fall −0.1% | not kept (sized) | entry below |
| 2026-11-10 | JIT | a cache of lookups by pc | goes stale on the epochs links do; value-checked links measured the equivalent | not tried | entry below |
| 2026-11-10 | devices | the PIT's counter read as arithmetic on the time (as DOSBox does) | already so: its tick is constant-time; a read costs the catch-up's machinery | nothing to change | entry below |
| 2026-11-10 | devices | lazy catch-up: a transaction skips its responder's catch-up when it can see nothing the ticks do | Lemmings −4.3% undrawn, −1.6% drawn; Jetpack +0.3%, One Must Fall 0 | kept | (this entry's commit) |
| 2026-11-10 | VGA | a chunky copy of video memory kept as the planes are written; 16 colours drawn from it (as DOSBox's `fastmem`) | drawn: Lemmings −18%, Jetpack −6%, One Must Fall −5.7%; undrawn: Lemmings +1.5%, others 0 | kept | (this entry's commit) |
| 2026-11-10 | buses | flattening, sized: the VGA's memory path written by hand as one function (the model's read_n, the local bus, the bridge, the ISA bus) | Lemmings −12.1% undrawn; Jetpack −0.5%, One Must Fall −0.6% | sizing (exact); the generic flattening is the lead | experiments/2026-11-10-flatten-vga-by-hand.crate.patch |
| 2026-11-10 | buses | flattening by reordering: the bridge's context again per device, that device's decode first | Lemmings +0.9%, Jetpack 0, One Must Fall +0.1% | not kept | experiments/2026-11-10-flatten-by-reordering.patch |
| 2026-11-10 | buses | flattening, the bridge alone sized by hand (the processor model's path kept) | Lemmings −7.6% | sizing (exact) | entry below |
| 2026-11-10 | buses | flattening: the bridge's context again per device holding that device alone, used where the generator proves the handler's calls all go to it | Lemmings −7.6%, Jetpack −3.5%, One Must Fall −0.3% undrawn | kept | e543fc9 |
| 2026-11-11 | JIT | superblocks: a hot run compiled with the runs that followed it, joined by seams | exact; One Must Fall's hops halved, but Lemmings +2%, One Must Fall +2.9%, Jetpack 0 | not kept | experiments/2026-11-11-superblocks.patch |
| 2026-11-11 | devices | `devices: lazy` (profile `lazy`): a write to what the ticks read skips the catch-up when that is `mem` alone (video memory, as DOSBox keeps it) | Lemmings −19.5% undrawn, −8% drawn; Jetpack −1.4%, One Must Fall −1.3% | kept (a concession) | dab3cbe |
| 2026-11-11 | buses | `bus: approximate`: only the processor's bus charges time (the ISA cycles and waits free) | Lemmings, Jetpack about 2x an emulated second: the PC runs faster and spins more; 273 a guest instruction against 264 | not kept | experiments/2026-11-11-bus-approximate.patch |
| 2026-11-11 | buses | flattening at the processor: its context again per bridge variant (bridge and device), proved for its space handlers; transaction-starting model code `#[inline]` | `lazy`: Lemmings 0.557 → 0.529 G (−5%), drawn −1.9%, Jetpack −0.8%, One Must Fall 0 | kept | ad19cad |
| 2026-11-11 | devices | a transaction whose handler writes nothing the device's ticks read leaves its deadline (not made due): the VGA's status reads | `lazy`: Lemmings −12.5%, drawn −4.5%, Jetpack −7.1%; `blocks` with ad19cad: Lemmings 0.692 → 0.608 G, Jetpack 1.114 → 1.029 G | kept | 1e7a6e8 |
| 2026-11-11 | JIT | a copy kernel into device memory: a `REP`'s writes to a flattened, lazy device range made as a block | exact against `lazy`; no change (Lemmings 0.463 → 0.468 G): its hot copy is `mov al, es:[di]; movsb; loop`, no `REP` | not kept | experiments/2026-11-11-device-kernel.patch |
| 2026-11-11 | JIT | a string instruction's element inlined on a larger budget (1000) where it is not repeating | `lazy`: Lemmings 0.463 → 0.434 G (−6.3%), Jetpack, One Must Fall 0 (a larger budget for every trial: One Must Fall +13 to +34%) | kept | c194001 |
| 2026-11-11 | buses | compiled code's access shims try the board's flattened paths first (`<space>_read_far`), not direct memory again | `lazy`: Lemmings 0.434 → 0.418 G (−3.7%), Jetpack, One Must Fall 0; byte accesses split by alignment (lanes constant) on top: 0.422 G, not kept | kept | 51ae0cd |
| 2026-11-11 | trace core | code writes by the byte: a write into a block of recorded code counts only on a byte that is code (a variable beside code is none); a cold run's entries counted where it is looked up | `lazy`: Jetpack 1.011 → 0.755 G (−25%), One Must Fall 0.677 → 0.640 G (−5.5%), Lemmings 0; `blocks`: Jetpack 0.775, One Must Fall 0.650, Lemmings 0.572 G | kept | 06d506d |
| 2026-11-11 | trace core | a run's bytes kept and compared when its block is written (left be when unchanged) | Jetpack −25% (as by the byte) but One Must Fall +8% (a compare at each write to a variable beside code); with the bytes marks, One Must Fall 0.676 against 0.640 G without it | not kept | experiments/2026-11-11-run-bytes-compared.patch |
| 2026-11-11 | JIT | a lower compile threshold (`MACHINE_JIT_HOT` 4096, 1024, 256) | Jetpack 1.011 → 1.555, 1.847, 2.923 G (its runs were recorded again after each write: compiling sooner compiled them again) | not kept (no code) | entry below |
| 2026-11-11 | JIT | a lower compile threshold again, with code writes by the byte (4096, 1024) | Jetpack 0.755 → 0.822, 0.934 G; Lemmings, One Must Fall worse too: the lukewarm runs' compiling costs more than interpreting them | not kept (no code) | entry below |
| 2026-11-11 | trace core | epochs bumped only when the watched value changes (registers compared, a partly watched register by its watched bits: `EFLAGS`'s VM) | Jetpack 0.755 → 0.749 G (value), → 0.696 G (bits); Lemmings, One Must Fall 0 | kept | 7976557 |
| 2026-11-12 | VGA | drawing: a dot one word (XRGB, not three bytes), a 16-colour line's two dot widths apart; `render` reads the display's bits of the sequencer and graphics controller (`dseq1`, `dseq3`, `dgc`), not the registers a program rewrites as it draws; a memo version only on a change (part of a state, a memory cell) | drawn every frame: Lemmings 1.367 → 0.632 G (drawing 0.95 → 0.22 G, DOSBox's 0.22), Jetpack 1.19 → 1.035 G, One Must Fall 0.91 → 0.865 G; undrawn 0 | kept | 7ca32c7 |
| 2026-11-12 | VGA | 256 colours: the DAC's colours kept as frame words (`pal`), one load a dot; mode 13h's bytes (two or four dots each) without the per-dot loop | drawn every frame: One Must Fall 0.865 → 0.721 G (drawing 0.22 → 0.08 G; DOSBox's 0.13), Jetpack 1.035 → 0.830 G (0.34 → 0.13 G; DOSBox's 0.15), Lemmings 0.632 → 0.623 G | kept | 9054def |
| 2026-11-13 | JIT | lazy flags: a loop head's and a join's bit fields (EFLAGS') passed as the leaves of the pure ops that made them (a template of at most 8 leaves), made again there; branches with different templates joined by selects | undrawn (`lazy`): Lemmings 0.414 → 0.479 G, One Must Fall 0.642 → 0.680 G, Jetpack 0.696 → 0.749 G; without the selects no change (0.414 / 0.642 / 0.696) | not kept | experiments/2026-11-13-lazy-flags.patch |
| 2026-11-13 | sema | lazy flags computed when read: `lazy view` (SPEC 11.0a), a rewrite of the checked program; `EFLAGS.arith = AluFlags<W>(...)` kept as its arguments with a tag and a mask in hidden registers, each flag read worked out alone; the records kept out of the JIT's speculation; `alu` reads CF only for ADC/SBB | undrawn (`lazy`): One Must Fall 0.642 → 0.625 G (compiled code 69.2 → 65.4 a guest instruction), Lemmings 0.414 → 0.413 G, Jetpack 0.696 → 0.697 G; `jit` exact | kept | f7f6418 |
| 2026-11-13 | 386 model | segment checks worked out at load: the descriptor cache carries its protected-mode check (`lo`, `hi`, `rd`, `wr`, by `make_segment`); an access tests the mode, one permission and two bounds; a real-mode load copies the check | undrawn (`lazy`): One Must Fall 0.625 → 0.593 G, Lemmings 0.413 → 0.416 G, Jetpack 0.697 → 0.697 G; `jit` exact | kept | 5438126 |
| 2026-11-13 | JIT | direct ranges: one compare a range (`a - lo` unsigned), no mirror check where the ranges lie in one period of the mask | undrawn (`lazy`): One Must Fall 0.593 → 0.581 G, Jetpack 0.697 → 0.692 G, Lemmings 0.416 G; chk 30.3 → 30.0 a guest instruction (both changes); `jit` exact | kept | cf074a3 |
| 2026-11-13 | VGA | the planes a word an offset (plane p in byte p), the latch a word; a write's mode, function and masks on the word (the registers kept expanded), the chunky copy made from it | undrawn (`lazy`): Lemmings 0.416 → 0.402 G; Jetpack, One Must Fall 0; the VGA's own byte read 89, write 157 host instructions before; 60 shots the same; `jit` exact | kept | 06d5722 |
| 2026-11-13 | generator | the bus's way through each model always inlined: transaction and space handlers, fns that start transactions and what they call (`#[inline(always)]`, was a hint the compiler declined) | undrawn (`lazy`): Lemmings 0.402 → 0.362 G, Jetpack 0.692 → 0.673 G, One Must Fall 0.581 → 0.579 G; a VGA byte read 258 → 177, write 320 → 248 host instructions; `jit` exact | kept | b325578 |
| 2026-11-13 | generator, VGA | the board's far access inlined into the JIT's shims (their constant width drops the other widths' paths); the VGA's bit spread a 256-entry table made at reset | undrawn (`lazy`): Lemmings 0.362 → 0.352 G, Jetpack 0.673 → 0.668 G, One Must Fall 0.579 G; 60 shots the same; `jit` exact | kept | 223c615 |
| 2026-11-13 | VGA | Input Status 1 first in `read_io`, and kept with the beam range it holds over (a line's start to its display end, or from there to its end), forgotten when the CRTC's timing or the character clock changes | undrawn (`lazy`): Lemmings 0.352 → 0.348 G, Jetpack 0.668 → 0.664 G; a 3DA poll 377 → 241 host instructions (the catch-up most of it); `jit` exact | kept | f8d156b |
| 2026-11-13 | language | `derived` state, memories and bundle fields (SPEC 8.3c): the VGA's and the segment cache's emulator state declared as following from the hardware's, kept by the compiler (no hand-written updates) | no change: Lemmings 0.348 G, Jetpack 0.661 G, One Must Fall 0.579 G; `jit` exact; 60 shots, the real-mode vectors (correctness and timing) the same | kept | 2b119f7 |
| 2026-11-14 | conformance | what the concession profiles keep, measured: `observe` (pictures a frame, sample streams), `keeps of` contracts and `machine conform` (SPEC 12.1) | `jit` = `emulate` on every frame, sample and byte in three games; `blocks` against `jit`: Lemmings the same pictures a frame apart (13 lines at most), One Must Fall and Jetpack play another game; `lazy` against `blocks`: the same run, 0 to 3.5% of frames over 24 lines apart | kept | c669b51 |
| 2026-11-14 | conformance | a concession in itself: saved states (any profile's build loads one), every profile run from each for a stretch, contracts with a `local` part (SPEC 12.2); and whether the long-run divergence is the profile's or the program's | from 37 states of three games, 2 M steps each: `jit` = `emulate`; `blocks` draws and plays as `jit` but for 3 Lemmings frames a line off; `lazy` at most 46 lines of a frame off. One Must Fall under exact `jit` with its key a frame later diverges further than `blocks` does | kept | 1626436 |
| 2026-11-14 | conformance | a corpus any clone can make: saved states without media (`mem ... { media }`: only the blocks written, a hash of the rest), the free media fetched and built by `media/` at the repository's root, manifests (`hdl/corpus/*.corpus`) from which `machine conform --corpus` derives the states under `reference` from power-on and checks their fingerprints (SPEC 12.3) | a state 6 MB where it was 41; 36 states of three games derived in under 2 minutes a case, the same fingerprints derived again; `jit` = `emulate`, `blocks` draws and plays as `jit`, `lazy` up to 105 lines of a frame off (its local claim widened from 64 to 128) | kept | 68829a0 |
| 2026-11-14 | conformance | how much of a picture differs: an observable taken `by N in C` is hashed in cells of C values too, and a relation may be `within N cells` (SPEC 12.1) | `lazy` against `blocks` over the corpus: all but 8 of 1,280 frames within 64 of 43,200 cells (0.15%); five within 0.65%; three frames of one Jetpack screen change 3 to 10%. The claim by rows (128 of 480) said none of this | kept | 219a130 |
| 2026-11-14 | observation | recording observables is off unless asked for (`System::observe(true)`): since c669b51 every build hashed the whole frame at every frame, compared or not | `lazy`, undrawn, host instructions an emulated second: Lemmings 1.524 G to 0.348 G, Jetpack 1.840 G to 0.662 G, One Must Fall 1.755 G to 0.578 G (what they were before observables) | kept | 219a130 |
| 2026-11-14 | measurement | speeds from the corpus (`bench/corpus_bench.py`): each manifest's workload from power-on on the free media, a window between each two of its state points; `--cold`: from each saved state | `lazy`, undrawn, G host instructions an emulated second: Lemmings 0.491 (its menu 0.32 to 0.38), Jetpack 0.719, One Must Fall 0.972 (its intro 1.5, its menu 0.62 to 0.75). From a loaded state the same code costs 2.2 times as much for the next 40 M instructions: a JIT core takes hundreds of millions to warm | kept | 878a211 |
| 2026-11-14 | measurement | why a cold JIT is slow: counts of what the trace core does (`System::trace_counts`, the harness's `PLAY_TRACES`) and the engine's own times (`MACHINE_JIT_STATS`), on One Must Fall's menu from a loaded state | not a fault of loading: a compile is 16 ms (8,900 IR instructions and 35 KB of code for a run of 16 guest instructions), code not yet compiled costs 484 host instructions a guest instruction against 81 compiled, so a run pays for its compile after some 9,000 entries, which is what `HOT` waits for | kept (counts only) | 7444600 |
| 2026-11-14 | JIT | a run recorded again over itself keeps its count of entries; and whether `HOT` is where it should be | no effect: the same 303 compiles, the corpus's figures the same to 0.1%. The runs recorded again are cold (a timer handler 18 times a second, pairs sharing a slot a few times a second). `HOT` at 4,096 / 8,192 / 16,384 / 32,768: One Must Fall 1.112 / 1.024 / 0.973 / 1.002 G, Jetpack 0.854 / 0.761 / 0.719 / 0.729, Lemmings 0.560 / 0.527 / 0.491 / 0.478 | not kept | experiments/2026-11-14-keep-entry-count.patch |
| 2026-11-14 | measurement | what a compiled step is made of: `MACHINE_JIT_STEPS` logs each step's IR instructions, split at its gate, its fetch, its semantics and its retiring | One Must Fall (5,499 steps compiled): 572 IR instructions a step: gate and checks 126, fetch 4, semantics 351, retiring 91. A memory operand is 430 to 550; `INC r16` is 382 and `Jcc` 246, a flag read inlining the lazy record's whole materialisation for each width; a run's first step carries interrupt recognition (up to 1,000). Building twice is 10% of a compile | kept (the log only) | f84fa3c |
| 2026-11-15 | JIT | dead trials pruned: a trial of inlining that came out too big was left in the function behind a branch on a constant, and compiled; `sink::prune` turns such branches into jumps and takes out what nothing reaches | 19% of the IR gone, 12% of the code bytes; `lazy`, undrawn, G host instructions an emulated second: Jetpack 0.719 to 0.699, Lemmings 0.491 to 0.480, One Must Fall 0.972 to 0.944 | kept | defc118 |
| 2026-11-15 | JIT | a lazy flag read as a call: each field of the lazy view read through a synthesized fn, inlined under its own budget where the record is known, called where not | One Must Fall to 400 M instructions: 107.35 G host instructions without, 106.95 G with (budget 60): 0.4%, 1% of the IR. The flag reads were not where the IR is | not kept | experiments/2026-11-15-lazy-readers.patch |
| 2026-11-15 | measurement | the IR by the fn that emits it: `MACHINE_JIT_ATTR` counts each lowered fn's and unit's IR instructions (not those of the fns within it), a step's phases, a cold path's stores, and failed trials by their fn | One Must Fall, 2.18 M emitted: `translate` (the segment check) 18%, a cold path's stores of constants 11.5% and of values 4%, failed trials of `interrupt` and `real_interrupt` 12.6%, retiring 7%; Lemmings: failed trials of `real_interrupt` 20%, `translate` 12%, constants 11% | kept (the log only) | 02b6b82 |
| 2026-11-15 | JIT | a fault found in a step that has stored nothing and called nothing leaves the run as it stood at the step's start, through one block a step, for the interpreter to make the step and find it (`Em::raise_or`); and a fn whose trials of inlining never fit is not tried (`Em::try_inline_of`) | One Must Fall to 400 M: 21% less IR, 24% less code, 107.35 G host instructions to 103.06 G. The corpus, `lazy`: Jetpack 0.699 to 0.693 G, Lemmings 0.480 to 0.468, One Must Fall 0.944 to 0.902 | kept | 02b6b82 |
| 2026-11-15 | JIT | the gate leaves the run too: the reset line, shut down, halted, and an interrupt at its first call (the acknowledge) leave as a fault does, for the interpreter's prologue to find; and a way out of the run does not store what a step's prologue sets again (the latches, `cycles`, `fetched`, `win_len`, `accesses`...) | One Must Fall to 400 M, the same end each time: `lazy` 103.06 G host instructions to 100.63 G, its IR 934 K to 782 K; `jit` 168.33 G to 146.17 G, its IR 2,398 K to 1,472 K. The corpus, `lazy`: Jetpack 0.693 to 0.682, Lemmings 0.468 to 0.460, One Must Fall 0.902 to 0.881; `jit` now 0.819, 0.662, 1.304 | kept | ec72a50 |
| 2026-11-15 | JIT | `HOT` measured again, now that a compile costs a quarter less | `lazy`, the corpus, G an emulated second (Jetpack, Lemmings, One Must Fall) at 4,096: 0.767, 0.504, 0.954; 8,192: 0.706, 0.483, 0.905; 11,585: 0.689, 0.463, 0.880; 16,384: 0.682, 0.460, 0.881; 23,170: 0.676, 0.451, 0.880; 32,768: 0.698, 0.455, 0.929. Flat from 11,585 to 23,170 | left at 16,384 | (no change) |
| 2026-11-15 | JIT | ways out of the run that owe the same fields the same values share a block; the retiring's two calls (devices caught up, the run's code checked) do not store what a step's prologue sets (`Em::call_aside`) | One Must Fall to 400 M: `lazy` 782 K IR instructions to 741 K, 100.63 G host instructions to 100.12 G; `jit` 1,472 K to 1,367 K, 146.17 G to 145.41 G. The corpus: `lazy` as it was to 0.5%; `jit` 0.819, 0.662, 1.304 to 0.813, 0.651, 1.297 | kept | 23bdd46 |
| 2026-11-15 | JIT | the retiring's calls as calls that touch only the board and the trace core's fields, the rest left owed | `jit`: 1,636 K IR instructions where 1,468 K, 170.65 G host instructions where 146.14 G: what a call stores, the ways out after it need not; `lazy`: another memory at the end | not kept | experiments/2026-11-15-retiring-calls-touching.patch |
| 2026-11-15 | measurement | where the host's instructions go, warm (perf by symbol over the last part of each corpus run, `lazy`), and which runs they are in (`System::trace_report`, the harness's `PLAY_TRACES`) | One Must Fall's intro: compiling 25%, steps not compiled and the dispatcher 41%, compiled code 21%, devices 11%; its menu 16%, 21%, 49%, 12%. Lemmings: compiled 49%, devices 26%, the shims of VGA accesses 15%. Jetpack: compiled 43%, devices 28%. The intro has 7,125 runs, 43% of its steps in runs not compiled | kept (the report only) | 5c094d9 |
| 2026-11-15 | JIT | the emitter's maps hashed quickly (`QuickHash` for the standard hasher) | building a run's IR a fifth quicker (1,032 ms to 826 over 230 compiles); One Must Fall to 400 M: 100.13 G host instructions to 97.59 G. The corpus, `lazy`: 0.680, 0.463, 0.877 to 0.672, 0.458, 0.855; `jit`: 0.813, 0.651, 1.297 to 0.800, 0.643, 1.262 | kept | 5c094d9 |
| 2026-11-15 | JIT | a run compiled after `HOT + HOT_LEN / (its instructions)` entries: a long run pays for its compile sooner than a short one | the corpus, `lazy` (Jetpack, Lemmings, One Must Fall; 0.681, 0.463, 0.878 as it is): 7,000 + 45,000/n: 0.710, 0.472, 0.883; 4,000 + 60,000/n: 0.743, 0.471, 0.894; 9,000 + 30,000/n: 0.698, 0.465, 0.890; 5,000 + 30,000/n: 0.735, 0.480, 0.901 | not kept | experiments/2026-11-15-threshold-by-length.patch |
| 2026-11-15 | JIT | Cranelift's single-pass register allocator (`MACHINE_JIT_REGALLOC=single_pass`, there already) | One Must Fall to 400 M: Cranelift's part of compiling 945 ms to 537, the code 3.99 MB to 7.05, the run 100.13 G host instructions to 109.53 G | not adopted | (a switch: no change) |
| 2026-11-15 | JIT | a join whose branches left the machine's fields as they found them is made without looking (`enter_pads`: nothing stored, nothing passed) | the same code; building 826 ms to 791 over 230 compiles; One Must Fall to 400 M: 97.59 G host instructions to 97.03 G. The corpus within 0.5% (`lazy` 0.671, 0.457, 0.851; `jit` 0.798, 0.642, 1.255) | kept | e5fb0c9 |
| 2026-11-16 | time | time in 64 bits: its unit the longest of which the clocks that move it (the processor's, the buses') are whole numbers, not the finest all clocks share; a device's own clock a ratio of it, caught up with a remainder kept | exact (the same pictures, memory and time, the time divided by the unit). The corpus, G host instructions an emulated second (Jetpack, Lemmings, One Must Fall): `lazy` 0.671, 0.457, 0.851 to 0.624, 0.418, 0.791; `jit` 0.798, 0.642, 1.255 to 0.734, 0.576, 1.138. Against DOSBox's dynamic core on the old windows: 1.6, 2.7 and 2.4 times its host instructions | kept | 3491f54 |
| 2026-11-16 | concession | a profile `quick`: `lazy` with `timing: approximate` (a fetch charged as if every code unit were fetched in turn) | fewer host instructions an emulated second (the windows: 0.30, 0.59, 0.51 G to 0.24, 0.45, 0.33) because fewer guest instructions run in one (2.57, 3.49, 5.37 M to 2.06, 2.52, 3.36): a slower 386, at the same 116, 181, 99 host instructions each (`lazy`: 116, 169, 95). Against DOSBox set to the same rate: 1.6, 2.6, 2.4 times, as before | not kept | experiments/2026-11-16-quick-profile.patch |
| 2026-11-16 | concession | `devices: lazy(<time>)`: a device caught up less than so long ago is not caught up again before an access (a register written that early, a status read that stale); what it raises by itself comes when due. A profile `coarse` on the 386 AT at 10 microseconds | host instructions a guest instruction, the guest's rate the same (2.57, 3.49, 5.37 M a second): Lemmings 116 to 107, Jetpack 169 to 150, One Must Fall 95 to 92; the corpus 128.6, 141.7, 177.4 to 122.2, 134.5, 174.9. DOSBox's dynamic core: 63, 59, 35. From shared states: the same samples and FM output, a frame within 73 cells of 43,200 | kept | 138a43c |
| 2026-11-16 | measurement | a guest instruction's host instructions by where they are spent, in each game's window under `coarse` (perf by symbol; the dispatcher's counts of steps compiled, replayed, made one at a time: `trace_counts` 8 to 11), and what the segment check costs | 96 to 98% of steps are compiled. Lemmings 107: compiled code 47, the VGA's model 19 and the shims to it 16, dispatcher 8. Jetpack 150: compiled 66, dispatcher 23 (a run is 15 steps), devices 28, interpreter 12. One Must Fall 92: compiled 49, dispatcher 14, devices 10, compiling 9. DOSBox's dynamic core in all: 63, 59, 35. Without the segment check: 104, 142, 87 | kept (the counts); the check's knob not built | c594ee3 |
| 2026-11-16 | JIT | runs chained in compiled code by a shim: at a run's end, the devices not due, `jit_chain_c` does what the dispatcher does between two runs and answers the next run's code, which is called | over half the entries chained (1.36 M of 2.53 M in Jetpack), the same end under `jit`; host instructions a guest instruction, chained and with the shim answering 0: Lemmings 109.6 and 110.2, Jetpack 158.1 and 161.2, One Must Fall 100.4 and 98.6, where the build without it has 107, 150, 92 | not kept | experiments/2026-11-16-chain-by-shim.patch |
| 2026-11-16 | measurement | the steps replayed by run (`trace_report`), and compiled code's host instructions by a step's part (`Em::part`, `bench/jit_parts.py`) | Jetpack to 180 s: 29.1 M steps replayed in the runs kept, 9.7 M in runs since compiled, 1.0 M in runs recorded again; a loop of seven instructions under `jit`: 45.9 host instructions a guest instruction (retiring 13.6, timing and semantics 12.6, no tag 10.7, gate 8.4) | kept | 8f8d084 |
| 2026-11-16 | JIT | what is computed and never used taken out before Cranelift (`sink::dce`) | the loop: 691 of 2552 IR instructions gone, 14560 to 13912 bytes, 46.3 to 45.9 host instructions a guest instruction; the corpus, `coarse`: 134.5, 122.2, 174.9 to 134.3, 122.2, 174.7 | kept | 8f8d084 |
| 2026-11-19 | measurement | what a split access's timing costs: `split => 0` in the 386's timing, `coarse`; and the dispatcher's function by region | host instructions a guest instruction, the windows: Lemmings 106.7 to 105.2, Jetpack 149.2 to 146.0, One Must Fall 92.0 to 90.3, the guest's rate as it was (2.57, 3.49, 5.37 to 5.41 M/s); half of `jit_burst`'s samples are in its head (the key, the link, the run entered), not the replay loop | not kept | experiments/2026-11-19-no-split-timing.patch |
| 2026-11-19 | JIT | runs chained in compiled code by a cell: the dispatcher leaves where it went (pc, code, the runs' generation, the three epochs, code memory's writes) with the run it came from; the run's end checks it in line and calls the code | the same end under `jit` and `coarse` chained or not (Jetpack to 200 M); host instructions a guest instruction, `coarse`, chained and with no cell made: Lemmings 110.3 and 110.9, Jetpack 162.1 and 158.3, One Must Fall 99.7 and 97.6, where the build without it has 106.7, 149.2, 92.0 | not kept | experiments/2026-11-19-chain-by-cell.patch |
| 2026-11-19 | generator | a flattened access to a device dispatched once by the address's place in a bus word (`match a & 3`), each place its own copy of the path with the low bits constant | exact; the windows, `coarse`, host instructions a guest instruction: Lemmings 106.7 to 98.9, Jetpack 149.2 to 147.2, One Must Fall 92.0 to 92.0, the guest's rate unchanged; the corpus, `coarse`: 134.3, 122.2, 174.7 to 133.4, 116.6, 174.1; `jit`: 166.8, 177.5, 254.9 to 165.9, 172.5, 254.3 | kept | be9c3ae |
| 2026-11-19 | generator | a port read's host instructions: counted by port, a ceiling by hand, then a flattened access to a range of fewer than 64 addresses dispatched by the address, each its own copy of the path | the status port 0x3DA is 5.8% of Lemmings' guest instructions and 5.1% of Jetpack's (the timer's 0x40 2.0%); straight to the VGA by hand: 98.9 to 95.4 and 147.2 to 144.3; by the address: 99.5, 146.5, 92.0 (98.9, 147.2, 92.0 without), the generated crate 5 minutes to build | not kept | experiments/2026-11-19-flat-by-port.patch |
| 2026-11-19 | concession | `conceded("<name>")` in a description and `concede: <name>;` in a profile; `segment_limits` and `aligned_time` on the 386; profile `loose` (`coarse` with both) | the windows, host instructions a guest instruction, `coarse` to `loose`: Lemmings 98.9 to 95.0, Jetpack 147.2 to 136.7, One Must Fall 92.0 to 84.6 (the guest's rate 2.57, 3.49, 5.37 to 5.41 M/s); the corpus: 133.4, 116.6, 174.1 to 125.4, 112.3, 155.7 | kept | 16cd80a |
| 2026-11-19 | measurement | what a route straight to a device could still save (by hand in copies of the generated crate), and each flattened port route a fn of its own | straight to the VGA, video memory's bytes and the status port: Lemmings 98.9 to 90.2 with the guest's rate 2.57 to 2.67 M/s (the time 2 units short an access: not a fair figure), Jetpack 147.2 to 144.0; the status port alone (above) 3.5% and 2.0%; routes outlined (exact): 99.0 and 147.6 | not kept | — |
| 2026-11-19 | concession | profile `trusting`: `coarse` with `segment_limits` alone (`loose` is now `trusting` with `aligned_time`) | the windows, `coarse`, `trusting`, `loose`: Lemmings 98.9, 96.7, 95.0; Jetpack 147.2, 139.2, 136.7; One Must Fall 92.0, 86.4, 84.6 (the guest's rate the same under `trusting`); the corpus, `trusting`: 127.5, 113.6, 159.4 (`coarse` 133.4, 116.6, 174.1); every frame, sample and FM entry `coarse`'s, the memory and time at the end in 34 stretches of 36 | kept | c0262b9 |
| 2026-11-19 | JIT | a store's code check: the page's word first (the block only where the page holds recorded code), and the hit shim a call that touches nothing of the processor | exact; the windows, host instructions a guest instruction: `coarse` 98.9, 147.2, 92.0 to 98.1, 144.3, 90.3; `loose` 95.0, 136.7, 84.6 to 94.3, 130.9, 82.5 (with no check at all: 93.4, 127.7, 79.8); the corpus: `coarse` 133.4, 116.6, 174.1 to 131.7, 115.9, 171.8; `loose` 125.4, 112.3, 155.7 to 120.9, 111.6, 153.4; `jit` 165.9, 172.5, 254.3 to 164.8, 172.4, 256.1 | kept | 48e5b70 |
| 2026-11-19 | JIT | a step whose only writes are direct stores asks a flag the hit shim raises, not code memory's write counts | `loose`: 94.7, 134.7, 83.0 with it, 94.7, 134.6, 83.0 without | not kept | experiments/2026-11-19-store-hit-flag.patch |
| 2026-11-20 | JIT | the calls compiled code makes on paths that go on, looked over; a port access's shim called as one that touches the access count and the cycles alone (as a memory access by the bus is) | exact; the windows, host instructions a guest instruction: `coarse` 98.1, 144.3, 90.3 to 94.2, 139.7, 90.3; `loose` 94.3, 130.9, 82.5 to 90.4, 126.3, 82.5; the corpus: `jit` 164.8, 172.4, 256.1 to 162.6, 169.3, 255.8; `coarse` 131.7, 115.9, 171.8 to 129.4, 113.1, 171.5; `loose` 120.9, 111.6, 153.4 to 118.6, 108.8, 153.0 | kept | 1886fea |
| 2026-11-20 | measurement | where One Must Fall's host instructions go (`loose`), and why its runs end; the board's edges delivered from a buffer that is kept | 432.8 M guest instructions in 20.7 M entries; 82% of entries are to another run of the same page (a branch that went the other way), 16% to another page; the buffer: `coarse` 90.3 to 88.8, `loose` 82.5 to 81.0 (Jetpack and Lemmings the same) | kept | 8b0b8c5 |
| 2026-11-20 | JIT | runs chained by a stamp: a run's end names the next by a cell, one comparison (the epochs, the runs' generation, code memory's writes added up, and the pc); the dispatcher's side enters it when the run returns | the same end under `jit` and `loose`, 68% of One Must Fall's run ends name a run; `loose`, chained, no cell made, without: One Must Fall 88.3, 84.6, 81.0; Jetpack 132.7, 131.4, 126.3; Lemmings 90.7, 92.1, 90.4 | not kept | experiments/2026-11-20-chain-by-stamp.patch |
| 2026-11-20 | measurement | what a step not compiled costs, and the threshold swept again | One Must Fall with nothing compiled: 513 host instructions a guest instruction (178 of them the replay loop's own); 2.2 to 3.4% of the windows' steps are not compiled: an eighth of each game's host instructions. `MACHINE_JIT_HOT` 16384, 4096, 1024, 256, from power-on: One Must Fall 122.5, 119.7, 137.0, 169.8; Jetpack 121.6, 128.1, 140.1, 165.5; Lemmings 112.6, 117.0, 127.7, 157.7: a compile costs some 30 M host instructions | — | — |
| 2026-11-20 | measurement | ours and DOSBox over five-minute windows (`compare_games.py --window`); the techniques side by side (`research/versus-dosbox/README.md`) | not drawing, host instructions a guest instruction (Lemmings, Jetpack, One Must Fall): `jit` 163, 188, 134; `coarse` 92, 129, 84; `loose` 88, 119, 77; DOSBox dynamic 63, 58, 36; normal 116, 112, 105. Drawing every frame, G an emulated second: `loose` 0.43, 0.53, 0.49; DOSBox dynamic 0.39, 0.35, 0.33 | — | — |
| 2026-11-20 | concession | the replay loop takes the profile's concessions: under `events: block` the boundary is asked at a run's first step only, under `sync: block` the devices are synced when the loop leaves the run | the corpus from power-on (Jetpack, Lemmings, One Must Fall): `coarse` 129.4, 113.1, 170.2 to 129.3, 112.1, 166.4; `loose` 118.6, 108.8, 151.8 to 118.4, 107.8, 149.0; `jit` the same. The windows: `loose` 81.0, 126.3, 90.4 (One Must Fall, Jetpack, Lemmings) to 73.7, 127.8, 89.9; `coarse` 88.8, 139.7, 94.2 to 87.2, 141.8, 93.8 | kept | 5fef758 |
| 2026-11-20 | measurement | a first tier of calls, its ceiling: every step of a compiled run a call of its instruction's fused step fn (a switch in the emitter for the measurement, taken out) | `loose`, the windows, host instructions a guest instruction: One Must Fall 427.6 (73.7 as it is), Jetpack 440.7 (127.9), Lemmings 394.6 (89.9): what a replayed step costs; compiled at 256 entries and not 16384, 3,246 compiles more cost 6.2 G host instructions: 1.9 M a compile of calls | not kept | — |
| 2026-11-20 | interpreter | the interpreter's step by source line; `finish` in line where no fault is raised, the delivery a fn apart | a replayed step (One Must Fall, `loose`, nothing compiled): 421 host instructions to 408; the corpus from power-on (Jetpack, Lemmings, One Must Fall): `jit` 162.6, 169.3, 254.5 to 161.3, 168.4, 252.2; `coarse` 129.3, 112.1, 166.4 to 128.5, 111.8, 164.2; `loose` 118.4, 107.8, 149.0 to 117.6, 107.4, 146.9; `reference` 615.4, 524.4, 804.2 with it | kept | 91145cd |
| 2026-11-20 | measurement | a lean replayed step, its ceiling (by hand in copies of the generated crate): the resets a recorded step's values replace left out; and the fetch charged at a run's first step only | One Must Fall, `loose`, nothing compiled: 408 host instructions a step to 401 (the same memory at the end), and to 383 with the fetch (not exact: the guest's rate 5.42 to 5.49 M/s) | not built | — |
| 2026-11-20 | JIT | the emitter over a backend (`back::Back`: values, blocks, variables, some forty instructions); Cranelift's builder is one | the same IR, run for run (One Must Fall, `loose`, to 300 M: 72 compiles, their instructions, blocks and bytes and the end the same); the corpus from power-on (Jetpack, Lemmings, One Must Fall): `jit` 161.3, 168.4, 252.2 to 161.4, 168.5, 252.4; `coarse` 128.5, 111.8, 164.2 to 128.5, 111.9, 164.4; `loose` 117.6, 107.4, 146.9 to 117.6, 107.4, 147.0 | kept | 39c4545 |
| 2026-11-20 | measurement | what a compile is made of: the IR by where it comes from, what of it is cold, Cranelift's passes; the single-pass register allocator for the quick tier alone; the page-straddling accesses as fns apart | 200 IR instructions and 40 blocks a guest instruction, 35% of the IR in cold blocks; Cranelift: register allocation 61% of its time (23% of a compile), lowering 16%, emission 7%; single-pass for the quick tier, `loose` from power-on: One Must Fall 115.1 to 130.2, Jetpack 121.5 to 131.3, Lemmings 111.2 to 118.1; the straddling fns apart: the same IR (they were calls already) | — | — |
| 2026-11-21 | measurement | what entering a run costs: runs capped at 8, 4 and 1 instructions (a switch in the generator, in a worktree, not kept) | `loose`, Lemmings' window, host instructions a guest instruction at 127, 9.5, 6.3 and 1.0 steps an entry: 89.7, 121.2, 141.1, 404.5: some 320 host instructions an entry and 87 a step; at one step an entry: `jit_burst` 159, compiled code 169 (the step's own 29, its gate 29, its retiring 59, entry and ways out 44). As the games run (30, 13 and 127 steps an entry): some 11 of One Must Fall's 74, 25 of Jetpack's 128, 2.5 of Lemmings' 90 | — | — |
| 2026-11-21 | measurement | an entry's parts looked at for what could go (the host code of runs of one instruction; `jit_follow` looking at the run before once); `MACHINE_GEN_STEPS` kept, a switch of the generator | `jit_follow` rewritten: Lemmings capped at 1 404.6 host instructions a guest instruction for 404.5, the windows the same: taken back | not kept | — |
| 2026-11-21 | wasm | a WebAssembly backend under the emitter (`machine-jit/src/wasm.rs`): a run recorded as blocks and written as a module; every block an arm of one `br_table` in a loop | the emitter's own tests made by both backends: 25 of their 28 runs as WebAssembly too (validated, run in an interpreter), the steps made and the machine after as Cranelift's; the other 3 call out. No speed measured: nothing runs it yet | kept | e098d9b |
| 2026-11-21 | wasm | the WebAssembly backend writes control flow by its shape: nested `block`s, `loop`s and `if`s from the dominator tree (Ramsey's way); the one `br_table` in a loop kept for a flow that has none | the emitter's tests: every run's flow has a shape; the 25 runs compared are valid and as Cranelift's, as before. No speed measured: nothing runs it yet | kept | 6fe8d3e |
| 2026-11-21 | wasm | the 386 AT built for `wasm32` and run under Node (`targets/i386/at386_wasm.rs`, `bench/wasm/build.sh`, `bench/wasm/run.mjs`): the `reference` profile, the interpreter alone | Lemmings' disk from power-on, 20 M and 100 M instructions: the time and the saved state's hash the native program's; 100 M in 3.0 s under Node 22 (33 M instructions a second) and 2.0 s natively (50 M) | kept | a020c46 |
| 2026-11-21 | wasm | the JIT core under Node: `machine-jit` without Cranelift for `wasm32` (an engine that hands a run's module to the host), the host's side in `run.mjs`, the board's host pointers 64 bits wide everywhere; a local's variable declared when it first holds a value not known | `jit`, 400 M instructions from power-on, the native program and Node: the time and the saved state's hash the same in Lemmings, Jetpack and One Must Fall; 75, 100 and 79 runs installed, none refused; 9.2, 11.6 and 22.5 s under Node for 5.6, 5.7 and 10.2 natively. The corpus natively: `jit` 161.4, 168.5, 252.4 to 161.0, 168.2, 251.2; `coarse` 128.5, 111.9, 164.4 to 128.2, 111.5, 163.3; `loose` 117.6, 107.4, 147.0 to 117.3, 107.1, 146.1 | kept | 58cf517 |
| 2026-11-21 | wasm | `coarse` and `loose` under Node; the writer counts instructions as Cranelift does (the emitter sizes its trials of inlining by the count) | 400 M instructions from power-on, the native program and Node, the time and the saved state's hash: `jit`, `coarse` and `loose` the same in Lemmings, Jetpack and One Must Fall (`loose` differed in two before the count was Cranelift's). Under Node: `coarse` 6.1, 9.0, 12.1 s for 3.4, 4.7, 6.9 natively; `loose` 5.6, 7.9, 9.4 s for 3.3, 4.3, 5.1 | kept | 2d43ce6 |
| 2026-11-21 | JIT | after a bulk kernel the ticks left before the devices' deadline are worked out again (`Em::clock_again`): the elements after the kernel's stop at it | the corpus from power-on (Jetpack, Lemmings, One Must Fall): `coarse` 128.2, 111.5, 163.3 to 128.2, 111.6, 161.9; `loose` 117.3, 107.1, 146.1 to 117.3, 107.1, 141.7; `jit` the same; `blocks` 134.0, 150.3, 177.8 with it. The contracts hold; `coarse` and `loose` under Node as natively | kept | 3d8c252 |
| 2026-11-21 | measurement | where Node's time goes, and the threshold there (`jit_set_hot` for a host with no environment; `run.mjs` times the modules it makes) | `loose`, 600 M instructions from power-on, natively and under Node, at 16384, 4096, 1024, 256, 64 entries: One Must Fall 8.3 and 11.6 s, 6.8 and 12.4, 7.8 and 14.8, 11.2 and 18.5, 14.0 and 25.5; Jetpack 7.4 and 11.0, 6.6 and 12.0, 9.1 and 14.2, 10.2 and 21.2, 15.0 and 28.9; the same saved state by both in all ten. A module made in 0.7 to 1.6 ms (20 to 33 KB a run). One Must Fall under Node by where: the runner's loop (dispatcher, replay, devices in line) 36%, compiled runs 27%, the VGA's `write_byte` 10% | kept | 9f10759 |
| 2026-11-21 | wasm | the corpus under Node (`bench/wasm/corpus.sh`): each stretch from its saved state by the native program and by the module, the instructions made, the time, the saved state and what was observed compared | `jit`, `coarse`, `loose`: 36 stretches of 36 the same each | kept | 12b9ebc |
| 2026-11-21 | wasm | a page (`bench/wasm/page`): the emulator in a worker, the picture on a canvas, keys; its emulator object driven from Node too (`smoke.mjs`) | under Node 22, `loose`, by the page's own object in 16 ms slices, drawing every frame: Lemmings 60 s emulated in 5.0 s (12 times real time, 46 M instructions a second, 4,649 frames); One Must Fall 100 s in 15.2 s (6.6 times) with Enter at 45 s, its main menu on the picture. The page itself not opened in a browser | kept | 4b3cda7 |
| 2026-11-21 | measurement | how many runs the WebAssembly writer refuses (a 128-bit value: the double shifts, the wide divides) | `loose`, 600 M instructions from power-on, `MACHINE_JIT_WASM_CHECK`: Lemmings 95 runs of 95 written, Jetpack 105 of 105, One Must Fall 90 of 90 | nothing to gain in these games; 128-bit values not written | - |
| 2026-11-22 | measurement | how compiled runs are left and what follows (the pool a run's shape could reach) | `loose`, 300 M to 600 M instructions from power-on: entries 2.5, 20.7, 13.4 M (Lemmings, Jetpack, One Must Fall): at 320 host instructions each 3%, 19%, 11% of the window. 96 to 100% of them go on to a compiled run; a way out has one target (two at most); none stopped for a deadline. Runs are 3 to 21 steps: a recording stops where a compiled run starts | measured; `experiments/2026-11-22-how-runs-are-left.patch` | - |
| 2026-11-22 | JIT | longer runs: a recording that goes on through another run's start (every recording; a run when first compiled; a compiled run after N steps a step) | corpus, `loose`, host instructions a guest instruction (Jetpack, Lemmings, One Must Fall), 117.3, 107.1, 141.7 before: every recording 113.8, 106.8, 169.1; when first compiled 110.6, 109.1, 145.5; after 100,000 111.9, 110.4, 143.3; 20,000 129.5, 111.3, 153.6; 500,000 126.9, 108.2, 141.8; 2,000,000 118.1, 107.5, 142.3. Entries fall 35 to 44%; the longer compiles and the code recorded anew cost what they save | not kept; `experiments/2026-11-22-record-through-starts.patch`, `2026-11-22-rerecord-hot-runs.patch` | - |
| 2026-11-22 | measurement | a compile by function, where compiling is most of the run (`loose`, One Must Fall, threshold 64); another allocator | of a compile: Cranelift's register allocator a quarter, the rest of Cranelift 22%, `malloc` and `free` 16%, the emitter 14%, collections 10%, our passes 6%; no fn of ours over 5% of it. jemalloc preloaded: 97.13 G to 95.76 G at 64, 56.47 G to 56.38 G at 16384 | measured: nothing to take out but IR | - |
| 2026-11-23 | device | the VGA's plain chain-4 write (a byte stored, by a derived flag of the registers), and the 16-colour chunky word not kept in chain-4 (made again when the sequencer leaves it) | exact (the picture and all a program reads; the saved state's bytes differ). One Must Fall, `loose`, 400 M from power-on: 56.47 G to 52.21 G; Lemmings 40.11 G to 40.30 G. The corpus (Jetpack, Lemmings, One Must Fall): `jit` 161.5, 169.3, 251.7 to 161.3, 169.8, 248.8; `coarse` 128.6, 112.1, 162.3 to 128.3, 112.6, 159.3; `loose` 117.7, 107.7, 142.1 to 117.5, 108.1, 139.1 | kept; a stale flag in its place not (`experiments/2026-11-22-chunky-stale-flag.patch`) | b5e4705 |
| 2026-11-24 | measurement | where a game's host instructions go in play, and compiled code's by the scope that emitted it (`MACHINE_JIT_SCOPES`, `bench/jit_scopes.py`) | `loose`, 300 M to 600 M: One Must Fall 118.5 a guest instruction, 72.6 of them compiled code; Jetpack 114.6, 55.0. Of One Must Fall's compiled code 28.2 has no tag: one run, a program's `rep movsw`, is 44% of it, and at every element passes 33 values to a join its kernel's call also reaches | measured | be89a30 |
| 2026-11-24 | JIT | a repeat's kernel, asked, leaves the run (the dispatcher comes back for the rest); not asked again in a repeat it made nothing of | the corpus (Jetpack, Lemmings, One Must Fall): `jit` 161.3, 169.8, 248.8 as before; `coarse` 128.3, 112.6, 159.3 to 126.8, 112.9, 157.5; `loose` 117.5, 108.1, 139.1 to 117.1, 108.0, 135.3. One Must Fall to 600 M: `loose` 75.74 G to 72.38 G, `coarse` 94.36 G to 92.47 G | kept; held by the instruction's address not (`experiments/2026-11-24-kernel-skipped-by-address.patch`) | be89a30 |
| 2026-11-24 | JIT | the JIT core's kernels make a fill's or a copy's write that is not to direct memory by the bus (a copy to video memory as a block), the periods' time less what the bus charged | One Must Fall to 600 M, `loose`: 72.38 G to 62.87 G, the saved state and the time the same (Jetpack and Lemmings level, the same). The corpus (Jetpack, Lemmings, One Must Fall): `jit` 161.3, 169.7, 248.8 as before; `coarse` 126.8, 112.9, 157.5 to 126.7, 112.9, 151.9; `loose` 117.1, 108.0, 135.3 to 117.0, 108.0, 132.9 | kept | 6a54491 |
| 2026-11-25 | description, JIT | a program's access is a user access only under paging (`user_access`: `CR0.PG == 1 && cpl() == 3`), so without it the level is not worked out; and a repeat's loop, where its second build does not know a constant the plan keeps, asks the machine for it and goes round while it is so (it was not made at all) | exact. The corpus (Jetpack, Lemmings, One Must Fall): `jit` 161.3, 169.7, 248.8 to 157.6, 168.2, 235.2; `coarse` 126.7, 112.9, 151.9 to 123.5, 110.5, 147.3; `loose` 117.0, 108.0, 132.9 to 113.4, 105.7, 128.0. With the level's change alone `coarse` One Must Fall was 162.9: a loop not made | kept | 1a43272 |
| 2026-11-25 | measurement, generator, device | Jetpack in play by function; a local given an array of constants and not assigned is a reference to the constant (the OPL's two tables were built at each call); the OPL's `listen` (the host's: off, no sample is made) | Jetpack, `loose`, 300 M to 600 M, 110.2 a guest instruction: compiled runs 48.4, the dispatcher and interpreter 17.2, the OPL 10.8, the VGA's status reads some 10, the PIT's catch-up 4.4. The tables: Jetpack to 600 M 64.08 G to 63.20 G, the others the same. `listen` off, by the page's emulator under Node, 120 s emulated: 8.9 s to 8.7 s | kept | b24255e |
| 2026-11-26 | measurement, JIT | the games' port reads in play, and wait loops skipped (a device's `steady(mask, n)` of the read it answers; a run that goes round on one read counts the rounds that would be the same) | 300 M to 600 M: Jetpack 14.9 M reads of Input Status 1 and 8.1 M of the PIT, Lemmings 16.9 M of the status, One Must Fall under 1 M in all; the loops are `in al,dx; test; jcc` (a sixth of the guest's instructions). A status read some 180 host instructions, by the model's layers. Skipping by the whole byte: 70% of Lemmings' rounds skipped, 5.7 a skip, but 57.07 G to 62.79 G (the registers compared whole, 128-bit division in the hint); the round's writes compared: 26 to 37 fields, over the words allowed, nothing asked, the hint alone 61.2 G | not kept; `experiments/2026-11-26-wait-loops-skipped.patch` | - |
| 2026-11-25 | JIT, language | wait loops skipped by the bits they test (`research/wait-loops`): the emitter shows a short run goes round on one bus read by some of its bits; a device says how long they hold (`steady(mask, n)`, asked for); `concede: waits`, made by `loose` | the corpus (Jetpack, Lemmings, One Must Fall), `loose` 113.4, 105.7, 128.0 to 108.6, 97.6, 129.7; `jit` and `coarse` as they were. 600 M from power-on, `loose`: Lemmings 57.08 G to 51.27 G, Jetpack 63.28 G to 59.51 G, One Must Fall 60.83 G to 61.38 G. `loose` keeps what it kept of `trusting`; the corpus under Node 36 of 36. With `repeat: bulk` alone, `blocks` did not keep `jit`'s FM and picture in a stretch of Jetpack | kept | 983ab67 |
| 2026-11-26 | JIT | a wait's written fields by what they are made from (a field read first and written must be made of nothing the round writes: `add bl, al` was taken for a wait), and waits on memory alone (no bus reached: rounds counted to the devices' deadline) | the corpus (Jetpack, Lemmings, One Must Fall), `loose` 108.6, 97.6, 129.7 to 108.7, 97.8, 129.9; one wait on memory found in the three games (One Must Fall, six steps, registers only) | kept (the rule; the waits on memory gain nothing here) | f891cc4 |
| 2026-11-26 | the machine | One Must Fall in a fight, and the 386 overclocked (`bench/wasm/build.sh PROFILE MHZ`: 66 and 100 MHz, the bus's clock kept) | under Node, `loose`, a fight: 25 MHz 5.8 times real time, 66 MHz 3.6, 100 MHz 3.0; the game slow at 25 MHz because a 386DX-25 is | measured; the page offers the clocks | |
| 2026-11-27 | the machine | a 486 AT (`At486Vga`: the 486's instructions on the 386's, a datasheet's timing, system memory through a bus of no clocks; `build.sh PROFILE 486`) | under Node, `loose`, One Must Fall in a fight: 27.6 M guest instructions an emulated second (the 386 at 25 MHz 4.9 M, at 100 MHz 15.8 M) at 4.2 times real time | measured; the page offers the machine | 23e69f9 |
| 2026-11-27 | the JIT | registers speculated on only if widely read (the hooks, or an eighth of the instructions): the x87's eight were, once the 486DX had them | One Must Fall on the 486DX, `loose`, 300 M guest instructions of a fight: 120.2 G host instructions to 40.0 G (401 to 133 a guest instruction); in the page's worker 0.4 to 0.9 of real time to 1.00 | kept; the 386's and Z80's generated code unchanged | 4f41145 |
| 2026-11-27 | wasm | a run's WebAssembly function shares its locals (a value's given back after its last read: in its block, or after the blocks and loops that read it) | One Must Fall on the 486DX, `loose`, the 365 modules of 70 emulated seconds compiled eagerly by Node 22: 2,459 ms to 713 ms, the worst 199 ms to 45 ms (18,535 locals to 6,224); the same saved state as the native program at 700 M | kept | 779865d |
| 2026-11-27 | the page | compiles kept apart (`jit_set_gap`), a lower threshold, runs capped at 24 steps: for the page's stops | in Chromium, One Must Fall: gaps of 20,000 to 1,000,000 steps within the noise; thresholds of 4,096, 1,024, 256 worse (silence 1.2, 3.0, 2.9 s in 45 for 0.2 to 0.4); the cap: the engine's worst compile 45 ms to 18 ms, the fight 40.0 G to 41.4 G host instructions, the page's turns no shorter | not kept; `experiments/2026-11-27-compiles-kept-apart.patch` (the cap is `MACHINE_GEN_STEPS`) | - |
| 2026-11-27 | the page, generator | the VGA's picture made by the graphics processor: the display's kernel (`Vga.dot_colour`, written as a shader by `machine shader --kernel`) run as a fragment shader from the state and planes the module hands over; the machine draws no lines and the worker converts no frame | the worker's share of time, One Must Fall: `reference` 386 in the user's browser 68 to 72% to 58 to 61% (0.23 ms a frame to hand over); `loose` 486 in headless Chromium 40 to 42% to 25 to 28% | kept, behind a checkbox; the picture is of the frame's end, not of each line's time | ef98440 |

## Entries

### 2026-11-10: where the games' windows go

`profile_game.py`, `blocks`, drawing none, host instructions a guest
instruction:

| | Lemmings | Jetpack | One Must Fall |
|---|---|---|---|
| total (DOSBox dynamic, whole: 63 / 59 / 36) | 306 | 348 | 139 |
| compiled code | 62 | 85 | 73 |
| the JIT's dispatcher and interpreted steps | 41 | 128 | 30 |
| the video memory path (buses, the VGA caught up) | 170 | 71 | 6 |
| devices, sound | 27 | 47 | 11 |
| compiling | 5 | 6 | 9 |

Jetpack's hot loop calls a routine that latches and reads the PIT, with
far calls and returns: runs of 2 to 5 instructions, 56 M entries in 120 s,
about 450 host instructions a hop. The entries below follow from this.

### 2026-11-10: the VGA's beam move within a line (kept, b95fa93)

- Idea: `advance` divided (`pos / line_dots`) at each catch-up, and a
  video memory access catches the VGA up.
- Change: the line's end and the frame's dots kept from the last line
  crossed; a write to the card's ports forgets them.
- Measured: Lemmings' window, `blocks`: 0.804 → 0.774 G drawing none,
  2.143 → 2.114 G drawing every frame.
- Exact: Lemmings' frame, memory and time alike at 240 M instructions.
- Learned: the division was a small part; the catch-up's own work (two
  dot clocks' divisions and calls) and its frequency remain (see the open
  leads: lazy catch-up).

### 2026-11-10: runs back before their start (kept, 857c893)

- Idea: a run ended at an instruction before its start, so loops whose
  head lay before the entry, and calls to routines earlier in the page,
  made runs of a few instructions.
- Change: a step's offset from the run's start is an `i16`; a run ends
  only at an instruction it already holds, within its page.
- Measured (windows, `blocks`, drawing none): One Must Fall 0.743 →
  0.694 G, Lemmings 0.774 → 0.769 G, Jetpack 1.164 → 1.165 G.
- Exact: `jit` and `trace` alike at 300 M instructions of Jetpack, and as
  the crate before.
- Learned: Jetpack's runs grew (13 instructions where 4) but are left
  where its branches and returns go otherwise than recorded: its entries
  did not fall (56.6 M).

### 2026-11-10: the next run entered from `jit_burst` (not kept)

- Idea: return less often to `run_until` between compiled runs.
- Change: after a compiled run, `jit_burst` follows the link (or looks up
  by address) and enters the next compiled run at once, with the checks
  the next burst makes; budget kept.
- Measured: Jetpack's window 1.164 → 1.202 G (+3%). Exact (Jetpack at
  300 M, the crate before).
- Learned: the hop's cost is not the return to the caller: it is
  following the link, looking up by address when it fails, and entering
  the run.
- Code: `experiments/2026-11-10-chain-in-jit-burst.patch`, on 857c893.

### 2026-11-10: four links a run (not kept)

- Idea: a routine returning to several callers churns two links into
  lookups by address.
- Change: `TLINKS = 4`, a new link put first (in place of the one at its
  pc, else a stale one, else the last).
- Measured: Jetpack 1.165 → 1.200 G (+3%); One Must Fall 0.695 G,
  Lemmings 0.769 G (unchanged).
- Learned: the failures were not for want of links (see the next entry:
  the address epoch).
- Code: `experiments/2026-11-10-four-links.patch`, on 857c893.

### 2026-11-10: compiled runs chained in compiled code (not kept, to retry)

- Idea: a run's end checks its link itself and hands the next compiled
  run's code to a small loop in `jit_enter`, without `jit_burst`,
  `jit_follow` or `jit_lookup`.
- Change: a table of compiled runs by slot (`JitTab`: code, address, pc,
  page, stamp, blocks, length), kept as runs are compiled, replaced,
  cleared and refreshed; at a run's last step, the two links checked
  inline (pc, address epoch, key epoch), the target's entry checked (code,
  address, pc, same page and count, blocks), nothing written to code
  since the last check, the steps allowed, running, not in reset; then
  `jit_next`, and the trace core's state as `jit_follow` sets it.
  `jit_enter` loops while a run hands on, its per-run bookkeeping kept.
- Exact: `jit` and `trace` alike at 300 M of Jetpack; the AT tests pass.
- Measured (`blocks`, drawing none, the same binary with
  `MACHINE_JIT_NOCHAIN`): Jetpack 1.175 → 1.237 G (+5%), One Must Fall
  0.697 → 0.714 G (+2.4%), Lemmings 0.769 → 0.776 G (+1%).
- Why: 8% of hops chained (3.0 M of 35.2 M calls). Of those that did not,
  26.5 M failed on the link's address epoch: every load of CS bumps it,
  and Jetpack makes a far call and a far return each iteration, so links
  are stale even when CS comes back to what it was (which is also why
  the Rust path looks up by address so often).
- Retry when: links are checked by value (the address state they were
  made under, as the run key is compared), not by an epoch.
- Code: `experiments/2026-11-10-chain-in-compiled-code.patch`, on
  857c893.

### 2026-11-10: links checked by value (not kept: mixed)

- Idea: a link is stale when the address epoch moved, and every far call
  or return (`CS_REAL`) and `POPF` (`EFLAGS.VM`) moves it, though the pc
  maps where it did. Compare what maps the pc instead.
- Change: what the istream's address, window and limit fns read besides
  the key and the pc is split: scalar registers, fields and the mode
  (`TAddr`; on the 386 `CR0.PE`, `CR0.PG`, `EFLAGS.VM`, `CS_REAL`, `CR3`)
  are snapshotted in each link and compared where it is followed; their
  writes still bump the epoch (a run stops) but not the address epoch;
  arrays (the TLB) still bump the address epoch.
- Exact: `jit` and `trace` alike at 300 M of Jetpack, and as before.
- Measured (`blocks`, drawing none, repeated: identical): Jetpack 1.165 →
  1.131 G (−2.9%), One Must Fall 0.694 → 0.703 G (+1.2%), Lemmings 0.768
  → 0.770 G (+0.3%).
- Learned: far-call-heavy real-mode code gains a little (fewer lookups by
  address); flat protected-mode code pays the snapshot's compare on each
  follow for little. Not worth its machinery alone.
- Code: `experiments/2026-11-10-value-checked-links.patch`, on d61f355.

### 2026-11-10: chaining with value-checked links (not kept)

- Idea: with links that survive far transfers, the chaining patch should
  fire on most hops.
- Change: both patches, and compiled code compares the link's snapshot
  (`jit_av_eq`, generated from the same cells: loads, shifts, masks).
- Exact: `jit` and `trace` alike at 300 M of Jetpack.
- Measured (`blocks`, drawing none, chaining against
  `MACHINE_JIT_NOCHAIN` in the same binary): Jetpack 1.139 → 1.187 G
  (+4%), One Must Fall 0.706 → 0.730 G (+3.4%), Lemmings 0.770 → 0.778 G
  (+1%). 40% of hops chained (14.1 M of 35.2 M; from 8%); the rest failed
  on the key epoch (CS, in the key, 7.4 M: compiled code does not compare
  the key by value), on blocks outside the run's checked mask (5.7 M), or
  ended where no chain code was emitted (6.9 M).
- Learned: a chained hop is not much cheaper than the Rust path's: what
  is left of a hop is the run's state stored and loaded across separate
  functions and the per-run bookkeeping kept in `jit_enter`'s loop (the
  `blocks` profile's device catch-up among it), and the checks emitted at
  every run's end (two links, their snapshots, the table) are paid
  whether it chains or not. Chaining pays only if runs share state across
  the hop (one function for runs that follow each other), not by moving
  the dispatcher's checks into compiled code.
- Code: `experiments/2026-11-10-chain-with-value-links.patch`, on d61f355.

### 2026-11-10: from how DOSBox does it: cheap leads (a)-(e)

DOSBox (0.74-3's source): linked blocks of host code (`CacheBlock::LinkTo`),
time as an instruction count with devices computed when asked (the PIT's
counter from the elapsed time, `timer.cpp`), memory one hop to a page
handler, the VGA's planes expanded to a chunky copy as they are written
(`fastmem`) and drawn in batches of lines, lazy flags. The cheap leads it
suggested, each measured (`blocks`, drawing none):

- (a) A catch-up that skips a clock whose last tick returned
  `0xFFFFFFFF` (sized in a generated crate, phase not kept, not exact):
  Lemmings 0.768 → 0.772 G, drawing 2.114 → 2.111 G. An idle clock's
  catch-up is a few instructions (a division is one); the VGA's 23% is
  its active clock, and how often it is caught up. A first try, the idle
  block deleted, left its deadline 0 and caught the VGA up at every sync
  (0.97 G): measure the deadline too.
- (b) `board_sync`'s gate (nothing due, no edge) inline at every step,
  the catch-ups and the rescan of the deadlines out of line: Jetpack
  1.165 → 1.149 G, One Must Fall 0.694 → 0.688 G, Lemmings 0.768 G.
  Code motion: Jetpack's `blocks` run alike at 300 M. Kept. The rescan
  (a minimum over 11 deadlines, `cmovb`s) is about a third of what is
  left of `after_step`, run after any device was touched.
- (c) `jit_enter` fetched the direct memories' pointers through the bus
  at each entry (55 M on Jetpack's window); fetched once (sized): −0.1%.
  Not kept.
- (d) A cache of `jit_lookup` by pc: not tried; it would go stale on the
  same epochs links do, and value-checked links measured that fix.
- (e) The PIT's counter as arithmetic on the time: our PIT's tick is
  constant-time already (a channel's count from `n`, the refresh
  channel's OUT not wired); a read costs the catch-up's machinery, not
  the counting.

### 2026-11-10: lazy catch-up (kept)

- Idea: a transaction catches its responder up first so that its handler
  sees the device as of now. When the handler can see nothing the ticks
  do, the catch-up only costs.
- Change: the generator works out, for each transaction a device
  answers and each space its ranges cover, the handler's reads and
  writes (states, mems, output ports, signals, through the model fns it
  calls; an `if` settled by the known `space` walked only where it goes,
  and nothing after a branch that returns), and its ticks'. When the
  ticks reach no bus, and the handler reads nothing they write and writes
  nothing they read, those ranges call the handler without the catch-up
  and without making the device due. On the 386 AT: the VGA's memory
  reads, the Sound Blaster's port reads, the fixed disk's `cs16`.
- Exact: `trace` and `jit` as before (frame, memory, time) at 240 M of
  Jetpack and of Lemmings.
- Measured (`blocks`, against `MACHINE_GEN_NOLAZY` from the same tree):
  Lemmings 0.768 → 0.735 G undrawn, 2.107 → 2.074 G drawn; Jetpack 1.149
  → 1.153 G; One Must Fall 0.688 G both.
- Learned: the first analysis walked on past a branch that returned, and
  counted the VGA's I/O path (`pos`, `blink`) against its memory reads.
  The VGA's memory writes stay caught up: the scanlines drawn after read
  the planes they write, which needs the drawing's own deadline (the next
  line's end) to be deferred exactly; that, and a chunky copy of the
  planes, are the VGA leads below.

### 2026-11-10: a chunky copy of video memory (kept)

- Idea: drawing a 16-colour dot gathered a bit from each of four planes
  (generated as checked variable shifts) and stored three bytes; with
  four plane reads recorded for the scanline memo a character, about 80
  host instructions a dot. DOSBox keeps the planes expanded to pixels as
  they are written (`VGA_UnchainedEGA_Handler`, `fastmem`).
- Change: `mem chunky: [u32; 0x10000]` in the VGA, each offset's eight
  dots' 4-bit colours, kept by `set_plane` (the byte's bits spread four
  apart, merged at the plane's bit: three shifts and masks); the 8-dot
  16-colour path of `render` reads one word a character and takes each
  dot's colour with a shift.
- Exact: Lemmings' frame and memory at 240 M as before (`jit`).
- Measured (`blocks`): Lemmings 2.074 → 1.696 G drawn, 0.735 → 0.746 G
  undrawn; Jetpack 1.761 → 1.656 G drawn, 1.153 → 1.154 G undrawn; One
  Must Fall 1.036 → 0.977 G drawn, 0.688 → 0.689 G undrawn.
- Learned: what is left of drawing a dot is mostly the three
  bounds-checked byte stores into the frame and the colour table's
  lookups: the generated loop, not the planes.

### 2026-11-10: flattening, sized

- Idea: a video memory access goes through the board, the processor
  model's `read_n`/`read_in` (A20), the local bus's decode (a 17-device
  context), the bridge's lanes, its `cs16` question (13 range checks, no
  time) twice a byte, the ISA decode (the VGA its 14th range), the VGA,
  and four `wait_state` transactions: the layers cost more than the
  device.
- Change (by hand, in a generated crate): `flat_vga_read`/`_write` on
  the board, tried after direct memory: the gate on each dword, the DMA
  controllers caught up when due (as the local bus does before the
  bridge), each enabled byte the VGA's read (or its catch-up, write and
  deadlines), 2 ISA clocks and its wait, 4 waits, then the local bus's 2
  clocks; anything else (a transfer past the window) by the layers.
- Exact: Lemmings and Jetpack at 240 M alike flattened and not (the same
  binary, `NOFLAT`).
- Measured (`blocks`, drawing none): Lemmings 0.749 → 0.658 G (−12.1%),
  Jetpack 1.155 → 1.149 G, One Must Fall 0.689 → 0.685 G.
- Next: the generator making this for every range a bridge passes on (a
  partial evaluation of the bridge's handlers for the range's space,
  width and lanes), I/O too (Jetpack's PIT reads).

### 2026-11-10: flattening by reordering the decode

- Idea: the bridge's handlers are generic over their context, so a
  second context type whose decode tries one device first would have
  rustc compile the bridge for that device, with the other 13 range
  checks (twice a byte for `cs16`) behind it. A call into the bridge
  picks the context by its address; any context is right for any address
  (the same decode in another order, where the ranges passed over do not
  overlap), so the choice is only a guess.
- Change: in the generator, a context per (bridge, device on a bus it
  masters), the device's arm first; the call into the bridge chooses by
  space, then range.
- Exact (Lemmings and Jetpack at 240 M alike with and without).
- Measured (`blocks`, none drawn): Lemmings 0.749 → 0.756 G, Jetpack
  1.155 → 1.155 G, One Must Fall 0.689 → 0.690 G.
- Why: the decode got short, but each context still holds every device
  (16 references copied in), so it can fall back to any of them, and
  the profile showed the copying and the calls not inlined costing what
  the decode saved.
- Outcome: not kept; superseded by the next entry, which removes the
  fallback by proving it is not needed.

### 2026-11-10: flattening, the bridge alone sized

- Idea: before writing the proof, size what evaluating the bridge alone
  gives (the processor model's `read_n` path and the board's context
  kept).
- Change (by hand, in the crate of the entry above): the local bus's
  call into the bridge, in memory space and the VGA's window, a
  straight-line function of the VGA's byte handlers, waits and catch-ups.
- Exact; Lemmings 0.749 → 0.692 G (−7.6%), against −12.1% for the whole
  path by hand: the bridge is about two thirds of it, the board's
  context and the processor model's layers the rest.

### 2026-11-10: flattening

- Idea: the reordered contexts, holding only the one device (and the
  signals and marks), used only where the generator has proved the
  bridge's handler cannot reach any other: every transaction it starts,
  through the model fns it calls, goes to that device within its ranges.
  Then the decode in the context is the device's arm alone, and rustc
  compiles the bridge straight through to it.
- The proof (`flat_calls` in `gen/system.rs`): an interval analysis of
  the handler with `space` known and `addr` in the device's range,
  shrunk by 0, 1, 3 or 7 bytes until the handler's own offsets (`a + 1`,
  `a + 2`) stay inside it. Flow-insensitive; additions and subtractions
  that cannot wrap, casts that fit, masks of high bits; anything else is
  unknown and the proof fails. A transaction without an address
  (`wait_state`) is allowed only where no other device answers it. Only
  devices that master no bus (a master's context holds everything).
- What it proves on the 386 AT: the AT bus controller's local reads and
  writes for the VGA's memory and ports, the PIT (40h-43h), the fixed
  disk's 1F0h-1F7h and the Sound Blaster's ports, and its system memory
  side (the DMA's cycles) for RAM and the boot ROM. Not the 1- and
  2-byte port ranges (61h, the PICs, the keyboard controller): which
  lanes a call uses is not known to the analysis, so the dword the
  handler might touch leaves the range.
- Exact: Lemmings and Jetpack at 240 M end alike with and without it
  (`blocks`), and `trace` and `jit` with it end as `trace` did before;
  the full test round passes.
- Measured (`blocks`, none drawn): Lemmings 0.749 → 0.692 G (−7.6%, the
  sizing above exactly), Jetpack 1.155 → 1.114 G (−3.5%, its PIT reads;
  the hand version of the VGA alone gave −0.5%), One Must Fall 0.689 →
  0.687 G.
- Outcome: kept. `MACHINE_GEN_NOFLAT` turns it off.
- Next: the board level, the other third of the VGA's path (the
  processor's 17-device context and the model's `read_n`). The same
  proof needs the address hook's mask, which is a wire (A20): a variant
  per gate value, or the board choosing after `cpu_addr`. Lanes known
  per access width would admit the narrow ports.

### 2026-11-11: superblocks (not kept)

- Idea: the hop between compiled runs (about 450 host instructions on
  Jetpack) is paid because each run is its own function; runs that
  follow each other compiled as one keep their state in registers across
  the hop (what the chaining entries above found chaining would need).
- Change (`gen/jit.rs`): at the optimised tier, a run is compiled with
  the runs its link leads to, one after another (at this address epoch,
  under the same key, up to 8 runs and 256 steps). At a run's end, a
  seam: going round to the first run's start if the pc is there, else
  on into the next run if the pc is at its start, the epoch is unchanged
  and its steps fit the budget, as the dispatcher would enter it (the
  trace core's current run and index set to it); else out, as at any
  run's end. The next run's first step is checked as a run's first step
  is. Each run's code is checked as it was compiled, at entry and at
  every code-write check (the slots it came from may hold other runs
  since); leaving within a later run, it is replayed on only while its
  slot still holds it.
- Exactness: `jit` with superblocks ends as `trace` does at 240 M of
  Lemmings and Jetpack. Two bugs on the way, both found by this check:
  going round added the function's whole length to the steps made
  (`Em::loop_back`, right only at the last step; now the steps through
  the step going round), and a first version left at the seam where its
  first run used to go round (most hot runs are loops whose exit was the
  link: 4.07 M of 4.08 M seams failed on the pc).
- Measured (`blocks`, none drawn, `MACHINE_JIT_NOSB` in the same
  binary): Lemmings 0.693 → 0.707 G (+2%), One Must Fall 0.693 → 0.713 G
  (+2.9%), Jetpack 1.126 → 1.127 G.
- Why (One Must Fall, 200 s profiled both ways): entries into compiled
  code fell from 38 M to 20 M and the dispatcher's share by 9%, but its
  cost an entry rose from about 370 host instructions to 640. A
  superblock leaving at a failed seam or inside a later run leaves the
  dispatcher a run that is rarely entered by its link, so it looks up by
  address. Compiling rose 10% (the superblocks compiled at the
  optimising tier on top of their runs), about what the dispatcher
  saved. Compiled code itself cost the same (56.3 k samples against
  56.9 k): runs sharing registers across the seam did not show. Jetpack
  makes none: its runs are joined by far calls and returns, which change
  CS, in the key.
- Learned: the hops a superblock removes are the cheap ones (followed by
  link); what is left costs more. For this to pay, a superblock must
  cover the paths actually taken, with its exits leading somewhere
  linked: built from counts of the hops taken (a trace tree growing
  from its hot exits) rather than from the last link, and the key
  compared by value at a seam for far transfers.
- Code: `experiments/2026-11-11-superblocks.patch`, on e543fc9.

### 2026-11-11: where the games' windows go, again

`profile_game.py` (`PROFILE_EXE`: the e543fc9 crate), `blocks`, drawing
none, host instructions a guest instruction (2026-11-10's in brackets):

| | Lemmings | Jetpack | One Must Fall |
|---|---|---|---|
| total (DOSBox dynamic, whole: 63 / 59 / 36) | 264 (306) | 329 (348) | 128 (139) |
| compiled code | 60 | 83 | 70 |
| the VGA | 87 | 33 | 2 |
| the board's buses | 45 | 20 | 4 |
| devices | 26 | 27 | 7 |
| the JIT's glue (entries, shims) | 20 | 82 | 16 |
| the interpreter | 20 | 53 | 12 |
| compiling | 5 | 7 | 7 |

Our compiled code alone costs about what DOSBox spends on everything
(Lemmings, Jetpack); the rest is what DOSBox does not model (an access's
bus cycles, the devices caught up to it) and the hops between runs.

### 2026-11-11: `devices: lazy` (kept, a concession)

- Idea: DOSBox's VGA writes video memory without drawing anything up to
  the present; lines are drawn at its own events. Ours catches the VGA
  up before a write to video memory, because the scanlines it draws
  later read the planes (lazy catch-up, 2026-11-10, refuses it).
- Change: a profile option, `devices: lazy`: the lazy catch-up's rule
  allows writes to what the ticks read where that is a `mem` alone (not a
  state: registers, which time the beam, still catch it up). With
  flattening, the VGA's memory writes now take the flattened path with
  no catch-up and no deadline. A profile `lazy`: `blocks` with it.
- Measured (windows): Lemmings 0.692 → 0.557 G undrawn (−19.5%), 1.642 →
  1.507 G drawn (−8%); Jetpack 1.114 → 1.098 G, One Must Fall 0.687 →
  0.678 G. Per guest instruction, Lemmings 264 → 212: the VGA 87 → 49,
  devices 26 → 12.
- What it changes: Lemmings' 18 shots over 90 s, and One Must Fall's 24
  over 240 s, byte for byte the same as `blocks` (they draw to pages
  they are not showing); Jetpack's differ in 3 of 18, by 104-176 pixels
  in 12-20 rows (a sprite, the score, drawn mid-frame). The end state
  (memory, time) is the same in all three.
- Outcome: kept, as a concession (`EXACT` false); `blocks` unchanged.

### 2026-11-11: `bus: approximate` (not kept)

- Idea: collapse the bus timing to an approximation, as DOSBox charges
  an access nothing past its instruction: only the processor's own bus
  charges time; the transactions a device starts (the AT bus
  controller's ISA cycles and wait states, the DMA's) are free.
- Measured: host instructions an emulated second doubled (Lemmings
  0.692 → 1.346 G, Jetpack 1.114 → 2.263 G; One Must Fall 0.699 G): the
  PC got faster, so in an emulated second the games ran more instructions
  (Lemmings 2.62 → 4.93 M), waiting on the retrace and the timer. A guest
  instruction cost no less (273 against 264): the time arithmetic it
  drops was never the cost; "the board's buses" is the layers.
- Learned: DOSBox's cheap accesses are cheap because there are no
  layers, not because they take no time; and it fixes the instruction
  rate (`cycles=`), which keeps a faster bus from turning into more
  spinning. Making accesses free without that is `cycles=max`.
- Code: `experiments/2026-11-11-bus-approximate.patch`.

### 2026-11-11: flattening at the processor

- Idea: the other part of the hand-flattened path (5c14dd4): the board
  building the processor's 17-device context, the local bus's decode,
  the DMA controllers' due checks, then the bridge; the bridge's side is
  flattened (e543fc9).
- Change: the processor's context again for each bridge variant, holding
  the bridge and the device; its local bus decode is the bridge alone,
  called with the bridge's variant. The board tries it before the full
  path for a space access whose width and address the proof admits,
  while the DMA controllers are not due (the bridge's arm would catch
  them up). The proof (`flat_calls`) learned what the processor model
  needs: model fns' return values, `if` expressions, comparisons, masks
  that change nothing in the interval (the A20 gate's) or keep low bits,
  and `if` statements walked only where the intervals send them (a byte
  read's `read_n` never splits): the VGA's memory and ports, the PIT's
  four ports, the fixed disk's, the Sound Blaster's.
- Measured (`lazy`, none drawn): Lemmings 0.557 → 0.545 G with the
  contexts; the layers were then separate calls (`fn_read_n`,
  `on_local_read`, `isa_read`), so model fns and handlers that start
  transactions are marked `#[inline]` (the variants' methods
  `#[inline(always)]` alone changed nothing): 0.529 G. Drawn 1.507 →
  1.478 G, Jetpack 1.098 → 1.089 G, One Must Fall 0.678 → 0.677 G.
  Lemmings is 202 host instructions a guest instruction (264 under
  `blocks` before `devices: lazy`).
- Exact: `jit` at 240 M of Lemmings and Jetpack ends as `trace` did.
- Left on Lemmings' path: the VGA's status port read (the beam caught
  up to report the retrace: `catch_up_vga`, `board_sync_due`,
  `on_port_read`, about 16%), which DOSBox answers from the time.

### 2026-11-11: a deadline kept after a status read

- Idea: a transaction catches its device up and then makes it due, so
  the next sync catches it up again and works every device's deadline
  out anew (`board_sync_due`). That is needed when the handler may have
  changed what the device schedules; a status read changes nothing its
  ticks read, and the deadline the catch-up just set stands. Lemmings
  polls the VGA's status for the retrace: after processor flattening,
  `catch_up_vga`, `board_sync_due` and `on_port_read` were about 16% of
  its window.
- Change: the generator leaves out the make-due after a transaction
  whose handler, in every space of the responder's ranges, writes
  nothing the device's ticks read (the effects analysis lazy catch-up
  uses).
- Exact: `jit` at 240 M of Lemmings and Jetpack ends as `trace` did; the
  full test round passes.
- Measured (none drawn): `lazy`: Lemmings 0.529 → 0.463 G (−12.5%),
  drawn 1.478 → 1.412 G, Jetpack 1.089 → 1.012 G (−7.1%), One Must Fall
  0.677 G. `blocks` (with the processor's flattening): Lemmings 0.692 →
  0.608 G, Jetpack 1.114 → 1.029 G, One Must Fall 0.687 G.
- Left: Jetpack's dispatcher (`jit_burst`, 24% of its window, spread
  over its whole body: the hop's bookkeeping, not one spot).

### 2026-11-11: a copy kernel into device memory (not kept)

- Idea: Lemmings copies about 10 M bytes into video memory in 90 s (98%
  of its `MOVSB` elements, all RAM to VGA), each a compiled step through
  the instruction and the flattened write; a kernel (`repeat: bulk`)
  makes a `REP`'s elements as a block, but only on direct memory.
- Change: under `devices: lazy`, where the board's flattened write to a
  device is lazy (no catch-up, no deadline: its effect does not depend
  on the time), the kernel may make it: `Bus::dev_ok`/`dev_write` (the
  write made through the flattened path with the time held, the time it
  took returned), each element's time compared with the last flattened
  access's (the measured period's) and any difference added to the
  charge (`jit_bulk_extra`). The exact profiles get none (their device
  writes are not lazy).
- Exact against `lazy`: Lemmings and Jetpack at 240 M end the same with
  it and without.
- Measured: no change (Lemmings 0.463 → 0.468 G, Jetpack 1.013 G, One
  Must Fall 0.678 G). The kernel ran about 1,500 times in 90 s, never on
  the video copies.
- Why: Lemmings' hot copy is not a `REP`. It is a masked blit through
  the VGA's latches: `mov al, es:[di]` (a read, loading the latches),
  `movsb`, `loop`, a byte at a time; the run goes round once a byte
  (its `MOVSB` has no `REP`: the compiled step rightly builds no loop).
- Next: what such a loop costs a byte in compiled code: the `MOVSB`
  element is an outlined call to the interpreter's fn (segment checks,
  then the board's write), and the latch read another; compiled code
  calling the board's flattened paths for a known segment directly would
  be DOSBox's one-hop page handler.

### 2026-11-11: a string element inlined where it does not repeat

- Idea: Lemmings' blit (`mov al, es:[di]; movsb; loop`) makes each
  `MOVSB` an outlined call to the interpreter's `movs` fn (the segment
  fns, the offsets, its read and write through the bus), because trial
  inlining (400 IR instructions) declines it: inlined, it is about 970.
- Measured, by `MACHINE_JIT_TRIAL`: 1000 for every trial makes Lemmings
  0.463 → 0.444 G but One Must Fall 0.678 → 0.911 G (compiling); 1000
  for the string elements alone, Lemmings 0.434 G but One Must Fall
  0.867 G; for the string elements at the optimised tier, One Must Fall
  0.759 G. Inlined string elements left One Must Fall's `REP` kernels
  making 42.7 M elements where they made 57.9 M (240 s): an inlined
  element interferes with the kernel's measured period.
- Change: a string instruction's lowering has two copies of its
  element: repeating (under the prefix: what the kernel takes) and not
  (an element alone, as in a `loop`, which no kernel takes). The second
  copy's calls inline on `JIT_TRIAL_ONCE` (1000; `MACHINE_JIT_TRIAL_ONCE`),
  the first's on the usual budget.
- Measured (`lazy`, none drawn): Lemmings 0.463 → 0.434 G (−6.3%),
  Jetpack 1.013 → 1.012 G, One Must Fall 0.678 → 0.677 G.
- Exact: `jit` at 240 M of Lemmings and Jetpack ends as `trace` did; the
  full test round passes.

### 2026-11-11: compiled code's accesses to the flattened paths first

- Idea: an access compiled code does not make inline (not direct
  memory) goes to a shim and the board's `mem_read`, which tries direct
  memory again (the gate's span, the memories' ranges) before the
  flattened paths: a hop DOSBox makes in one.
- Change: the `Bus` trait's `<space>_read_far`/`_write_far` (the access,
  by default); the board's tries its flattened paths first, then the
  ordinary access (the paths' ranges and direct memory do not overlap,
  so the order changes nothing); the compiled code's shims call them.
  A write compiled code declined because it hit recorded code still
  reaches the board's direct path.
- Measured (`lazy`, none drawn): Lemmings 0.434 → 0.418 G (−3.7%),
  Jetpack 1.012 → 1.011 G, One Must Fall 0.677 G.
- Also sized, by hand on the generated crate: a byte access split four
  ways by its alignment (so the bridge's lanes are constants): 0.422 G,
  no better; not kept.
- Exact: `jit` at 240 M of Lemmings and Jetpack ends as `trace` did; the
  full test round passes.

### 2026-11-11: code writes by the byte

- Idea: Jetpack's dispatcher was a quarter of its window, and nearly
  half of that interpreting: `trace_burst` (32% of `jit_burst`'s
  samples, a run's rest replayed), `step` (14%), `jit_lookup` (18%,
  finding by address). Of 52 M lookups in 120 s, 21.9 M found a run not
  compiled, 3,357 runs; the hottest (one step, at 1d396h) was looked up
  6.9 M times and never compiled.
- On the way: its count reached the threshold, was compiled, and four
  entries later was a new recording, its count 0: its page's write count
  went up by one between them, the run's block (`mask` 0x80) written.
  Jetpack keeps variables in its code's 128-byte blocks; the board marks
  code by block, so a write to the variable was a write to code. Lower
  thresholds made it worse (4096: 1.555 G, 256: 2.923 G): compiling
  sooner compiled it again sooner. (Neither the code cache's limit nor
  the entry guard was involved: counted, none.)
- First try: a run keeps its instructions' bytes; when its block has
  been written, it holds if they are as they were (then marked as code
  again). Jetpack 1.016 → 0.760 G, but One Must Fall 0.677 → 0.733 G:
  each write to a variable beside code then cost a comparison, the block
  being marked again. Not kept (`experiments/2026-11-11-run-bytes-compared.patch`).
- Change: each direct memory marks, within the blocks of code, the bytes
  that are (`<mem>_cbits`, a bit a byte); a write into a block of code
  counts as a code write only on a byte of code (`code_hit`, which every
  write path, compiled code's included, goes through). Also a cold run's
  entries are counted where it is looked up (`jit_lookup`), and compiled
  there at the threshold, not after the step that entered it (neutral
  here; every entry at its start is seen there).
- Measured (none drawn): `lazy`: Jetpack 1.011 → 0.755 G (−25%), One
  Must Fall 0.677 → 0.640 G (−5.5%), Lemmings 0.418 → 0.417 G. `blocks`:
  Jetpack 1.029 → 0.775 G, One Must Fall 0.687 → 0.650 G, Lemmings 0.608
  → 0.572 G (with the steps since 1e7a6e8).
- Exact: `jit` at 240 M of Lemmings and Jetpack ends as `trace` did; the
  full test round passes.

### 2026-11-11: epochs bumped only on a change

- Idea: after code writes by the byte, Jetpack's dispatcher was still
  12.6% of its window: `trace_burst` 37.5% of it (lukewarm runs, 4.2 M
  lookups of runs not yet hot over 3,354 runs: a lower threshold again
  costs more, 4096: 0.822 G, 1024: 0.934 G), `jit_lookup` 20%. Of 35 M
  attempts to follow a link in 120 s, 7.4 M succeeded; 24.6 M found the
  link's address epoch stale.
- Why: the address epoch (what maps the pc to its address, beside the
  run's key) was bumped by every assignment to watched state: each far
  transfer set `CS_REAL` to 1 (it was 1), each `POPF` rewrote `EFLAGS`
  (only its `VM` bit maps the pc). Every bump cuts every link: each
  (run, next run) pair is looked up again.
- Change: an assignment to watched state bumps the epochs only when it
  changes the value (the interpreter compares, `Em::write` compares in
  compiled code, nothing emitted where both are known equal); a whole
  register of which an epoch watches only some fields bumps it only when
  those bits change (`trace_bump_masks`; `Em::write_watched`).
- Measured (`lazy`, none drawn): comparing values, Jetpack 0.755 → 0.749 G
  (follows succeeding 7.4 → 14.3 M; `load_flags` still bumped 41 K times
  in 120 s, each cutting every link); with the watched bits, 0.696 G
  (−7.8% in all). Lemmings 0.417 G, One Must Fall 0.642 G: unchanged.
- Exact: `jit` at 240 M of Lemmings and Jetpack ends as `trace` did; the
  full test round passes.

### 2026-11-12: drawing

- Where it went: drawing every frame, Lemmings' window cost 1.37 G an
  emulated second against 0.42 G drawing none (DOSBox: 0.22 G for its
  drawing); `fn_advance`, with `render` inlined, 68% of it. Lemmings' menu
  is the EGA's 640x350: 350 lines a frame, and in steady state every line
  redrawn every frame (1 M calls of `render`, 1 M drawn), about 60 host
  instructions a dot: the palette lookup and three bounds-checked byte
  stores.
- Why every line: `render`'s memo found something it read newer each
  frame. Over 1000 frames: `seq` and `gc` every frame, the CRTC timing
  (its start address: the banner scrolls) in 59%, the DAC in none. A
  program rewrites the sequencer's and graphics controller's registers as
  it draws (map mask, write mode, bit mask); `render` reads two of their
  registers' display bits, but the memo versioned each register file
  whole, at every element written.
- Change (the VGA model): a dot is one word (`frame: [u32; 720 * 480]`,
  red, green, blue in bits 16, 8, 0), a line's 16 colours a word each,
  one store a dot; the 16-colour path's single and doubled dots in two
  loops; `render` (and `char_dots`) read `dseq1`, `dseq3`, `dgc`, kept
  by the port writes, the display's bits alone. The generator: a write to
  part of a state, or to a memory cell, stamps a memo version only when
  it changes the value (a whole state already did). The host's readers
  (`at386_test.rs`'s shots and hash, `vga_test.rs`) read the word.
- Pictures: Lemmings' 9, Jetpack's 12 and One Must Fall's 20 shots byte
  for byte the same as before. The machine: `jit` at 240 M ends with the
  same memory and time (the frame hash's format changed).
- Measured (`lazy`): drawn every frame, Lemmings 1.367 → 0.632 G (its
  drawing 0.95 → 0.22 G; `render` now redraws 56% of the lines, the frames
  the start address stays put), Jetpack 1.19 → 1.035 G (0.50 → 0.34 G),
  One Must Fall 0.91 → 0.865 G (0.27 → 0.22 G); drawing none unchanged.

### 2026-11-12: drawing 256 colours

- Where: after the word frame, One Must Fall's and Jetpack's drawing cost
  0.22 and 0.34 G an emulated second, DOSBox's 0.13 and 0.15. Their
  256-colour lines drew each dot through `put`: the pel mask, the DAC's
  three components loaded and packed, in a loop over the character
  clock's dots dividing for each its plane.
- Change (the VGA model): `pal`, the DAC's 256 colours as frame words,
  kept as each component is written (port 3C9h); `put` and a line's 16
  colours read it. A 256-colour character clock of 8 dots (each byte two)
  or 16 (mode 13h, the dot clock halved: each byte four) draws its four
  bytes' words straight; other widths as before.
- Pictures: the 41 shots byte for byte the same. Drawing none unchanged.
- Measured (`lazy`, drawn every frame): One Must Fall 0.865 → 0.721 G,
  Jetpack 1.035 → 0.830 G, Lemmings 0.632 → 0.623 G: every game's
  drawing now at or under DOSBox's (0.08 / 0.13 / 0.21 G against 0.13 /
  0.15 / 0.22 G).

### 2026-11-13: lazy flags

- Idea: One Must Fall's hottest run computes EFLAGS bits that nothing
  reads before they are written again. Carry them round a loop and across
  joins as what made them (the operands of the pure ops) rather than as
  bits, so a bit no path reads is never made, as DOSBox's lazy flags.
- Change (machine-jit, `emit.rs`): each pure op's recipe recorded; a bit
  field's template (at most 8 leaves, 96 nodes; no division, which a
  select's dummy leaves could make divide by zero); a peeled loop head
  and a join take the leaves as block parameters and emit the template
  again. Branches whose templates differ meet in a chain of selects over
  branch-indicator leaves. A back-edge whose bits are not of the head's
  templates first left the run; then the run was built again with those
  bit fields not lazy (`lib.rs`, up to three more builds, the last with
  none lazy).
- Measured (`lazy`, undrawn, host instructions an emulated second):
  first Lemmings 0.414 → 0.848 G (28 runs leaving at every back-edge:
  interpreter 29 → 104, glue 13 → 83 a guest instruction). Rebuilt on a
  mismatch: Lemmings 0.479, One Must Fall 0.680, Jetpack 0.749 G against
  0.414 / 0.642 / 0.696; the compiled code itself 59 → 83 a guest
  instruction (Lemmings). Without the selects (only branches with the
  same template lazy): 0.414 / 0.642 / 0.696, no change.
- Exactness: `jit` unchanged where checked (before the selects).
- Outcome: not kept. Made again at the head, a template costs what the
  bits did, and passing its leaves more; Cranelift at `opt_level=none`
  removes nothing a path does not read, and the selects add work on every
  path. Lazy flags would pay only with the bits made where read (at the
  exits and the flag-reading instructions), not at every head and join.
  Patch: `experiments/2026-11-13-lazy-flags.patch`.

### 2026-11-13: lazy flags computed when read

- Idea: what QEMU (`cc_op`, `cc_src`, `cc_dst`) and DOSBox (`lflags`) do:
  an ALU operation keeps its operands, and a flag is worked out only when
  read. Not in the JIT this time (the entry above) but in the model, so
  that every backend has it and the record is ordinary state: compiled
  code carries and stores operands it has anyway, and works out at a
  `jcc` only the flag it tests.
- Change:
  - The language: `lazy view` (SPEC 11.0a). A rewrite of the checked
    program (`machine_sema::lazy`), before every backend: a write of the
    view from a unit returning its bundle stores the unit's arguments in
    hidden registers (one per argument, a tag naming the unit, a mask of
    the bits the record holds); a read of one of its fields works out
    that field (`AluFlags<W>(slots).zf`) while the mask holds it; a wider
    read puts the record's bits into the stored value; any other write of
    the bits stores them and takes them out of the mask.
  - The 386: `lazy view arith` on EFLAGS; `alu` reads CF only for ADC and
    SBB (it was read for every operation, now a lazy CF is worked out).
  - The JIT's speculated registers (`jit_spec_regs`, those few
    instructions write) leave the records out: written inside `alu`, they
    counted as written by none, and a run ended at every ALU operation
    (first measured: Lemmings 4.10 G, 862 compiles in 20 s against 106 in
    40). Counting writes through called fns instead also dropped CS_REAL
    and CR0/2/3, which the base speculates on usefully.
- Measured (`lazy`, undrawn, host instructions an emulated second):
  One Must Fall 0.642 → 0.625 G, Lemmings 0.414 → 0.413 G, Jetpack 0.696
  → 0.697 G. A guest instruction (`profile_game.py`): One Must Fall 119 →
  116, its compiled code 69.2 → 65.4; Lemmings 159 → 157.
- Exactness: `jit` unchanged (Lemmings ram 465c43d9a544405b, Jetpack
  65b84fec71367577); the isa tests and the full round pass.
- Outcome: kept. Small, because flags were small: One Must Fall's flag
  work was about 8% of its hottest loop, itself 13% of the window; the
  other games' time is in memory accesses, devices and run hops.

### 2026-11-13: the memory access path

- Where: a DOSBox-style page table for memory was the plan, but compiled
  code already reaches RAM directly (over 90 s of Lemmings about 16 M
  accesses went by the bus, nearly all VGA latch copies; One Must Fall
  and Jetpack fewer). A perf map of the compiled runs
  (`MACHINE_JIT_PERFMAP`) and a histogram of their instructions showed
  what an access costs:
  - chk (real mode, `lazy`): 30 host instructions a guest instruction,
    its one read about 45 (limit check, VM, A20, the ranges, the load,
    split and bus-unit time).
  - One Must Fall's hottest run (11.8% of its window, protected mode): a
    32-bit read about 90: segment checks ~30, per-step checks ~20 (epoch,
    interrupts), load and time ~20, ranges ~16, the deadline ~8. DOSBox
    spends about 10.
- Change 1 (the 386 model): `in_segment` worked out the protected-mode
  check from the rights on every access (null, code or data, readable,
  writable, expand-down, B). The cache now carries it (`lo`, `hi`, `rd`,
  `wr`), made when a segment is loaded (`make_segment`, every literal
  through it); an access tests the mode, the one permission its kind
  needs and two bounds. Real and virtual-8086 mode still check the limit
  alone, so a cache carried across a mode change acts as before. A
  real-mode load keeps limit, rights and B, and copies the check (built
  anew it cost Lemmings and Jetpack about 1%).
- Change 2 (the JIT's direct accesses): one compare a range, `a - lo`
  unsigned against `hi - lo - (n - 1)`, in place of two and an AND; the
  mirror check left out where every range of the group lies in one
  period of the memory's mask (it cannot fail there).
- Measured (`lazy`, undrawn, host instructions an emulated second):

  | | before | segments | + ranges |
  |---|---|---|---|
  | One Must Fall | 0.625 G | 0.593 G | 0.581 G |
  | Jetpack | 0.697 G | 0.697 G | 0.692 G |
  | Lemmings | 0.413 G | 0.416 G | 0.416 G |

  chk, N passes less 0: 27.79 → 27.52 G (30.3 → 30.0 a guest
  instruction).
- Exactness: `jit` unchanged (Lemmings ram 465c43d9a544405b, Jetpack
  65b84fec71367577); the isa tests, the program suites and the full round
  pass.
- Outcome: kept, both. Left in the access: the per-step checks and the
  deadline, and the time charged (split cycles, bus units).

### 2026-11-13: the VGA's planes as words

- Where: Lemmings' blit (`mov al, es:[di]; movsb; loop`, a byte a trip,
  short rows) makes about 20 M VGA accesses in its 50 s window, 0.4 M an
  emulated second, read and write alike; the path is about 37% of the
  window, some 390 host instructions an access. Each layer measured
  exactly (a test calling it 10 M times in Lemmings' VGA state at 45 s,
  `perf stat`, less none): the board's far access 258 a read, 320 a
  write; the processor model's bus cycle 228 / 276; the AT bus 171 / 171;
  the VGA's own `read_byte` 89, `write_byte` 157.
- Change (the VGA model): `planes` a word an offset, plane p in byte p,
  and the latch a word. A write works on the word as DOSBox does: the map
  mask, set/reset and enable set/reset kept as words of the four planes
  (`VgaPlanes`), the bit mask in every byte, as the registers are written;
  the mode's value, the function and the bit mask on the word; the planes
  written where the mask holds. The chunky copy is made from the word
  (only the planes' writes change it, so it was their spread already).
  Colour compare is three word operations. The display reads a byte of
  the word (`plane`).
- Measured (`lazy`, undrawn): Lemmings 0.416 → 0.402 G; Jetpack 0.692 G
  and One Must Fall 0.581 G unchanged; Lemmings drawn 0.605 G.
- Exactness: `jit` unchanged (Lemmings ram 465c43d9a544405b, Jetpack
  65b84fec71367577); the 60 shots (18, 18, 24) byte for byte the same; the
  full round passes (the tests that read `planes` read its bytes).
- Outcome: kept. The layers above the VGA remain, about 170 host
  instructions an access.

### 2026-11-13: the bus's way through the models inlined

- Where: above the VGA's own read and write (89 / 157 then), the layers
  of a VGA byte access cost about 170 host instructions: the board's far
  access, the processor model's bus cycle, the AT bus's lanes and pair.
  The generator marked the fns that start transactions `#[inline]`, so
  that a flattened access would be one function; the compiler declined
  for the larger ones (the AT bus's `read_pair`, called twice), and each
  layer's lanes, checks and time were made at run time apart.
- Change (`gen/system.rs`): `#[inline(always)]` for every transaction and
  space handler, every model fn that starts transactions, and the fns a
  handler that starts them or such a fn calls, transitively (the A20
  gate, wait states, the bus width, the prefetch check). The VGA's own
  `read_byte` and `write_byte` stay calls.
- Measured: by hand on 18 fns first (the same numbers), then by the rule.
  The layers, each with those below it, host instructions a call (read /
  write): the board 258 → 177 / 320 → 248, the processor 228 → 109 / 276
  → 170, the AT bus 171 → 102 / 171 → 165, the VGA itself 75 / 144 (the
  planes as words). The chain's time folds to one constant addition, the
  A20 gate to an AND. Games (`lazy`, undrawn): Lemmings 0.402 → 0.362 G,
  Jetpack 0.692 → 0.673 G, One Must Fall 0.581 → 0.579 G. The crate
  builds in 261 s.
- Exactness: `jit` unchanged (Lemmings ram 465c43d9a544405b, Jetpack
  65b84fec71367577); the full round passes.
- Outcome: kept. Left: the board's dispatch (the width, a range test for
  each of its variants with the DMA deadlines, the lanes), about 70; the
  VGA's own work, a write's four bit spreads for the chunky copy among
  it.

### 2026-11-13: the far access inlined, the spread a table

- Where: after the bus's way was inlined, a VGA byte access cost 177 host
  instructions a read, 248 a write: the board's far access about 70 of
  that (a test of the width, then each width's range variants, each with
  the DMA deadlines), the VGA's own read and write 75 and 144 (a write's
  chunky word four bit spreads of about seven operations).
- Change: `{space}_read_far` and `_write_far` `#[inline(always)]`
  (`gen/system.rs`): inlined into the shims, whose width is a constant,
  the other widths' tests drop out. The VGA: `mem spread: [u32; 256]`,
  `VgaSpread` of every byte made at reset, a write's chunky word four
  loads.
- Measured (`lazy`, undrawn): Lemmings 0.362 → 0.352 G, Jetpack 0.673 →
  0.668 G, One Must Fall 0.579 G. The crate builds in 275 s (261).
- Exactness: `jit` unchanged; the 60 shots byte for byte the same; the
  full round passes (its DOS boot once failed early under `jit` while a
  benchmark crate built beside it; alone, and that crate's tests alone,
  it passes).
- Outcome: kept, both.

### 2026-11-13: the status port remembered

- Where: Lemmings polls 3DA (`in al, dx; test al, 8; jz`) about 7.2 M
  times in its 50 s window, Jetpack 22.4 M in 120 s (and 9.4 M reads of
  other ports): about 15% and 10% of their windows, 377 host instructions
  a poll (a test calling `io_read_far(0x3DA)` 10 M times, time moved 37
  processor clocks each, less the time alone).
- Change (the VGA model): `read_io` tests 3DA/3BA first. `status()` keeps
  its value with the beam range it holds over: within a line the
  display bit changes at the display's end and the line's end, the
  retrace bit only between lines, so from the line's start to its
  display end, or from there to its end (`st_lo`, `st_hi`, `st_val`);
  forgotten (`st_hi` 0) at reset and when the CRTC or the sequencer is
  written (the timing, the character clock: all the bits depend on).
- Measured: a poll 377 → 241, of which the catch-up before it 201 (both
  dot clocks, a division each, the tick; it also carries the line ends'
  work that the VGA does whether polled or not). Games (`lazy`, undrawn):
  Lemmings 0.352 → 0.348 G, Jetpack 0.668 → 0.664 G, One Must Fall 0.579
  G.
- Exactness: `jit` unchanged; the full round passes.
- Outcome: kept. The polls themselves remain: a loop that does nothing
  but read the status until it changes could be run to the change in
  one step (the status is a function of time, its range known), as an
  idle loop.

### 2026-11-13: derived state

- Why: the day's speed work put emulator state in the hardware's
  description, kept by hand beside what it follows from: the VGA's
  expanded registers (`xmap`, `xsr`, `xesr`, `xbit`), display copies
  (`dseq1`, `dseq3`, `dgc`), CRTC timing `t`, palette words `pal`, chunky
  copy and spread table; the segment cache's `lo`, `hi`, `rd`, `wr`. A
  description another backend derives from (RTL) should hold the
  hardware's state alone.
- Change: the language's `derived` (SPEC 8.3c). `derived name: T =
  expr;` and `derived mem name: [T; N] [i] = expr;` in a model (a
  rewrite of the checked model, `machine_sema::derived`: after every
  write to what they read, worked out again, a memory's element at the
  written index, `a * i + b` reads inverted; made at construction);
  `derived` bundle fields (worked out in every literal; one whose fields
  they read are the same fields of one value takes that value's, as the
  real-mode segment load). The VGA and `Segment` declare theirs;
  `make_segment` and the hand-written updates are gone. Left by hand:
  the VGA's status memo (`st_lo`, `st_hi`, `st_val`), which needs the
  beam range it holds over (an overlay's work).
- Measured: Lemmings 0.348 G, Jetpack 0.661 G, One Must Fall 0.579 G
  (unchanged within 0.5%).
- Exactness: `jit` unchanged; the 60 shots the same; the real-mode 386
  vectors as before the day (1,757,673 passed, 29 failed, 997
  undefined-flag leaks; timing 44.2% exact, 77.0% within 1), and the
  `trace` profile's end states as before the day; the full round passes.
- Outcome: kept.

### 2026-11-14: what the concessions cost, measured

- Why: `blocks`, `quantum` and `lazy` were recorded as concessions with
  their speed, and checked by hand against end states and a few
  screenshots. What an observer sees differ was in comments.
- Change: `observe` in a system (an observable's entries: a snapshot each
  time its trigger is assigned, by rows; the values written to a memory;
  a snapshot at the end), recorded by the generated components; `keeps
  of <profile> { name: equal | within N rows [shifted S] [but E[%]] |
  free; }` in a profile; `machine conform` runs one harness under each
  profile and compares entry for entry by the contract (SPEC 12.1).
  `fast` renamed `reference`, the generated `EXACT` `CORE_EXACT`.
- Measured (the 386 AT, every frame drawn; Lemmings and Jetpack to 240 M
  steps, One Must Fall 240 s):
  - `jit` of `emulate`: every picture, sample, FM value, memory and time
    equal in all three.
  - `reference` against `emulate` (Lemmings, by checkpoints): memory and
    time differ (14 ms in 89 s), picture and sound equal.
  - `blocks` of `jit`: Lemmings 2,199 of 6,154 frames differ entry for
    entry, 1,901 of them `jit`'s next frame; shifted one, at most 13
    lines. Jetpack: 440 frames more than 16 lines off even shifted. One
    Must Fall: the runs part a third of the way in (916 of some 2,200
    distinct pictures in both; the Sound Blaster's samples equal for 94
    chunks of 938, then not). The FM output equal in all three.
  - `lazy` of `blocks`: samples, FM, memory and time equal in all three;
    pictures more than 24 lines apart (shifted one) in 1 of 6,154 frames
    (Lemmings), 3.5% (Jetpack), 1.3% (One Must Fall).
- Learned: `events: block` is not "the same machine, events a little
  late" to a program whose play hangs on timing: it is another run of
  it. `devices: lazy` is a picture concession alone. A long run from
  power-on measures a concession only until the program's own
  sensitivity takes over; what it does in itself needs both profiles
  started from one saved state for a few frames.
- Outcome: kept (the tool and the contracts as measured).

### 2026-11-14: a concession in itself, from saved states

- Why: over long runs `blocks` showed other pictures and samples than
  `jit` in two games of three. Whether that is `blocks` or the games
  could not be told from runs started at power-on.
- Change: `System::save_state` / `load_state` (SPEC 12.2: what the
  description declares, in named sections; any profile's build of the
  system loads it; what a build keeps beside the state is forgotten or
  worked out again). `machine conform --record-states` and
  `--from-states`: every profile run from each saved state for the
  harness's stretch, each stretch judged by the contracts; `keeps of P {
  ...; local { ... } }` says what holds over such a stretch. A crate
  whose text has not changed is not written, so not built again.
- Checked: a machine restored at 40 M and at 80 M steps (Lemmings,
  `emulate`) reaches the memory and time at 120 M of the run that never
  stopped. A state saved by `emulate` loaded into `jit`, `blocks` and
  `lazy`: `jit` equals `emulate` from all 37.
- Measured (12 states each of Lemmings and Jetpack, 13 of One Must Fall,
  from `emulate`; 2 M steps from each, drawn):
  - `blocks` of `jit`: Lemmings 3 of 623 frames differ, by one line;
    Jetpack 0 of 432; One Must Fall 0 of 406, and its 28 chunks of
    samples equal.
  - `lazy` of `blocks`: Lemmings 0 of 623; Jetpack 44 of 432, at most 46
    lines; One Must Fall 13 of 406, at most 43. Samples equal.
- The program's own sensitivity (One Must Fall, 700 M steps, against
  `jit`): `jit` with the key press 1,000 instructions later is the same
  run; 100,000 later (about a frame), 25% of its distinct pictures are
  shared and the samples are equal for 95 chunks of 600; `blocks`, 38%
  and 94 chunks. Both part at the same place. Each run is a whole game
  (11,956 and 11,960 frames, 1,430 and 1,431 distinct pictures, 600 and
  601 chunks of samples).
- `lazy` looked at: in Jetpack's longest stretch of differing frames (26
  frames, a screen wipe), a frame differs in 262 lines but 1,290 pixels
  of 256,000: the wipe's two edges a step early below the beam.
- Learned: `blocks` neither draws nor plays anything wrongly; over a long
  run it shows a timing-sensitive program's own variation, less than the
  exact machine shows for an input a frame late. It does cost
  repeatability across profiles (a recorded input, a comparison of long
  runs). A first hollow result (every picture equal) came from states
  recorded with drawing off: `draw_every` is the VGA's state and came
  back with them; the harness now sets it again after a load, and the
  report says how many entries each claim was judged over.
- Outcome: kept.

### 2026-11-14: a corpus any clone can make

- Why: the 37 states the last entry measured from were 1.5 GB (223 MB
  without the disks), made under `jit` on AMI's BIOS and IBM's VGA BIOS:
  not committable, and not makeable from a clone.
- Change, in three parts.
  A memory marked `media` (`mem image: [u8; N] { media }`: the diskette,
  the fixed disk, the ROMs) is saved as the 512-cell blocks the model
  wrote since the host filled it and a hash of the rest; loaded over the
  same media only (SPEC 12.2).
  The scripts that fetch FreeDOS, HimemX, the Bochs BIOS's source and the
  three freeware games (each by SHA-256) and build the ROMs and disks
  moved from `hdl/bench/i386` to `media/` at the repository's root,
  fetching into `media/cache` and building into `media/built` (neither
  committed); the builds are the same bytes each time (`media/SHA256SUMS`,
  `build.sh --check`).
  A manifest a case (`hdl/corpus/lemmings.corpus`, `jetpack`, `omf`):
  the system, the media by hash, the run, and a 64-bit fingerprint of
  each state. `machine conform --corpus` derives the states under
  `reference` from power-on, refuses a state whose fingerprint is not
  the manifest's (`--record` writes them), then runs each profile from
  each state as `--from-states` does (SPEC 12.3).
- Measured: a 386 AT state is 6 MB (41 with its disks). Under
  `reference` on the free ROMs the three games reach their menus (12 M
  instructions a second: 300 M, 396 M and 720 M instructions derived in
  25 to 60 s); derived twice, the 36 fingerprints are the same. From
  those states, 2 M steps each: `jit` equals `emulate` in everything;
  `blocks` draws and plays as `jit` (no picture, sample or FM entry
  differs; memory and time do, as claimed free); `lazy` equals `blocks`
  but in pictures: 46 of Jetpack's 419 (the worst 105 rows of 400) and 6
  of One Must Fall's 373 (66 rows). Its local claim was 64 rows, kept on
  the old states (46 at most) and not on these: now 128.
- Exactness: nothing generated for a run changes but the write hooks of
  media memories (a bit set a write to a disk's image). Found on the
  way: under an approximate profile a machine loaded from a state does
  not go on as the saved one does (it has compiled nothing yet, and such
  a profile ends its runs where its compiled code does); the test claims
  it of exact profiles only.
- Outcome: kept (68829a0).

### 2026-11-14: how much of a picture differs

- Why: the corpus made `lazy`'s local claim go from 64 rows to 128
  (105 of a Jetpack frame's lines differ from `blocks`'), and a count of
  lines does not say whether that is a dot a line or the lines whole.
- Change: `observe { picture = vga.frame by 720 in 8 at vga.frames; }`
  hashes each row's cells of 8 values too (16 bits a cell; 43,200 a
  frame, 86 KB an entry in the observation file, `MOBS3`), and a
  relation may be `within N cells`; `machine conform` counts the cells
  that differ and says them as a share.
- Measured, `lazy` against `blocks`, 2 M steps from each of the corpus's
  36 states (1,280 frames): Lemmings equal; of Jetpack's 48 frames that
  differ, 45 are within 64 cells (0.15% of the picture; 14 within 16)
  and three, in the one stretch where it changes screens, differ in
  1,227, 1,962 and 4,466 cells (3%, 5%, 10%: a band of the screen a
  frame early or late); of One Must Fall's 11, six are within 16 cells
  and five between 120 and 278 (0.65%).
- Outcome: kept (219a130). `lazy` now claims `local { picture: within 64
  cells shifted 1 but 3; }`: what it draws from a shared state is the
  same picture to 0.15%, but for up to three frames of a stretch while
  a screen is redrawn. That last is the concession's visible cost, and
  is now said rather than hidden in a row count.

### 2026-11-14: observation off unless asked for

- Why: a regression, found while adding cells. Since observables
  (c669b51) a trigger's hook ran in every build: the VGA hashed its
  whole frame (345,600 words) each time `frames` was assigned, whether
  or not anyone would compare the run. The speeds below were not
  measured again after that commit, so it went unseen for five commits.
- Change: a component's log has `on` (off from reset); `snap` and
  `wrote` return at once when it is off; `System::observe(on)` turns
  every observed component's log on or off (forgetting what it held),
  and a loaded state keeps the setting. The harness turns it on when
  `CONFORM_OUT` is set.
- Measured (`win.sh`: perf's host instructions an emulated second over
  each game's window, `lazy`, undrawn), with the hooks always recording
  (cells included) and with recording off: Lemmings 1.524 G and 0.348 G,
  Jetpack 1.840 G and 0.662 G, One Must Fall 1.755 G and 0.578 G. The
  second figures are those recorded before observables (0.348, 0.661,
  0.579).
- Exactness: nothing a run computes changes; the corpus's 36 states
  have the fingerprints recorded and every claim is kept.
- Outcome: kept (219a130). A speed is now measured again after any
  change to what generated code does on a device's path, whatever the
  change is for.

### 2026-11-14: speeds from the corpus

- Why: the speeds here were taken over three windows chosen by hand,
  from power-on on AMI's BIOS and IBM's VGA BIOS, by a script in the
  scratch directory: not repeatable from a clone, and only of each
  game's menu.
- Change: `bench/corpus_bench.py`. For each corpus manifest and profile
  it builds the system and runs the manifest's workload under perf from
  power-on to each of the points where the manifest saves a state; the
  host's instructions between two points are a window (the boot's is
  reported and left out of the case's figure). `--cold` measures from
  each saved state instead (`machine conform --corpus --derive` makes
  them): `--steps` instructions after `--warm`. The harness no longer
  presses a key that falls after a short run's end.
- Measured, `lazy`, undrawn, host instructions an emulated second (and
  a guest instruction), 11 windows a case, 6 minutes for the three:
  Lemmings 0.491 G (151), its menu's windows 0.32 to 0.38 G where the
  old window said 0.348; Jetpack 0.719 G (163), from 0.42 to 2.2;
  One Must Fall 0.972 G (218): its intro 1.2 to 1.5 G (280 to 400 a
  guest instruction), its menu 0.62 to 0.75 where the old window said
  0.578. The old windows were each game's cheapest scene.
- Found on the way, from saved states: a machine just loaded is slow
  for long. One Must Fall's menu, the same 40 M instructions: 3.26 G
  host instructions in the run from power-on, 7.18 G from a state
  loaded 100 M instructions before (179 a guest instruction, not 81);
  still 109 after 300 M. Its profile then is 28% compiling, 3% in the
  run from power-on. Lowering the thresholds does not warm it sooner:
  with `MACHINE_JIT_HOT=64 MACHINE_JIT_HOT2=1000` the same stretch
  costs 600 a guest instruction and stays there (932 runs compiled in
  60 M instructions). Neither is understood yet (open leads).
- Outcome: kept (878a211). The corpus figure, not the menu windows, is
  what a change is measured against from here.

### 2026-11-14: why a cold JIT is slow

- Why: from a loaded state One Must Fall's menu cost 2.2 times what it
  costs in a run from power-on, for hundreds of millions of
  instructions, and compiling sooner made it worse (the last entry).
- Change: counts, no behaviour. The trace core counts each run it
  keeps by what was in its slot (nothing; the same run, without or with
  compiled code; another run, without or with), each compile by its
  cause (hot; the optimised tier) and each run whose guard it gave up
  on: `tr_stat`, `System::trace_counts()` (zeros without a trace core),
  printed by the harness with `PLAY_TRACES`.
- Measured, `lazy`, One Must Fall's menu (a state saved by the same
  build at 900 M instructions; perf's instructions, differences of
  runs):
  - Nothing compiled (`MACHINE_JIT_HOT` out of reach): 484 host
    instructions a guest instruction. Warm, in the run from power-on:
    81.
  - A compile (`MACHINE_JIT_STATS`, 69 of them in 140 M instructions
    from the state): 16.4 ms each, for a run of 16 guest instructions on
    average: 8,900 IR instructions, 35 KB of host code (550 IR
    instructions and 2.2 KB a guest instruction). 40% of it building
    the IR (twice, for a run that goes round), 14% moving stores, 47%
    in Cranelift. At some 60 M host instructions a compile and 400
    saved a guest instruction, a run of 16 pays for itself after about
    9,000 entries: `HOT` (16,384) is where it should be for what a
    compile costs.
  - So the run from power-on compiled 302 runs in its first 1,000 M
    instructions (and one more in the next 40 M); the loaded machine
    compiled 52 in its first 100 M, 67 by 140 M, 90 by 300 M, and
    meanwhile replays the rest at six times the cost. That is the whole
    of it: loading loses nothing but the compiled code.
  - With `MACHINE_JIT_HOT=64 MACHINE_JIT_HOT2=1000`: 213 compiles and
    100 optimised compiles in 40 M instructions, and 205 compiled runs
    replaced in their slot by another run (none at the default
    thresholds): the table is direct-mapped, and with everything
    compiled early, runs that share a slot throw each other's code
    away. 600 host instructions a guest instruction, for good.
  - Beside it, at any threshold: a run is kept over the same run
    (same address, pc and key, not yet compiled) 945 times in 40 M
    instructions warm, 24,600 times in the run from power-on, and over
    another uncompiled run 733 and 29,300 times. Each starts the
    newcomer's count of entries at nothing, so a run recorded again
    and again (its page written beside it) never reaches `HOT`.
- Exactness: none changed (four counters added on cold paths).
- Outcome: the counts kept (7444600); the cause is what a compile costs.
  What follows from it is in the open leads.

### 2026-11-14: a run's count kept, and where `HOT` should be

- Idea: the counts showed runs recorded again over themselves 24,600
  times in One Must Fall's run from power-on, each starting its count
  of entries at nothing; if hot code is among them it is never
  compiled. Keep the count (and, recorded over its own compiled code,
  wait twice as long each time).
- Change: `trace_close` carries `hits` from the run in the slot when it
  is the same run without code; a `redone` count doubles the entries
  asked for.
- Measured (`corpus_bench.py --profiles lazy`, host instructions an
  emulated second): Jetpack 0.719 G before and after, Lemmings 0.491
  and 0.491, One Must Fall 0.972 and 0.973; One Must Fall's counts to
  1,040 M instructions the same in every column (303 compiles). What is
  recorded again, logged over 60 M instructions of its menu: six runs
  of one routine at 2367Dh to 236ECh, 192 times each (18 times a
  second: the timer's handler, which writes its own code's block every
  tick), and pairs of runs that share a slot and take turns in it some
  90 times each (25EC9h and 1A9F45h, 1D2F00h and 1A2F70h, ...). All
  cold: none would reach `HOT` with its count kept.
- And the threshold, by the environment (`MACHINE_JIT_HOT`), the same
  figures: at 4,096 entries Jetpack 0.854, Lemmings 0.560, One Must
  Fall 1.112; at 8,192: 0.761, 0.527, 1.024; at 16,384 (as it is):
  0.719, 0.491, 0.973; at 32,768: 0.729, 0.478, 1.002. It is where it
  should be; compiling sooner costs more than the replay it saves.
- Exactness: unchanged (when a run is compiled is not seen).
- Outcome: not kept (`experiments/2026-11-14-keep-entry-count.patch`).
  Two runs a slot is not tried: at this threshold no compiled run is
  replaced by another, and a lower one loses whatever the table does.
  What is left is the compile's own cost.

### 2026-11-14: what a compiled step is made of

- Why: a compile costs 16 ms, 550 IR instructions a guest instruction
  (why a cold JIT is slow). Which instructions, and which part of each.
- Change: a log, no behaviour. With `MACHINE_JIT_STEPS` set, each step
  emitted says its instruction and how many IR instructions it added:
  its gate and checks (the run's check, the speculation guards, reset,
  interrupts, halted), its decode state and fetch charge, its timing
  entry and semantics, and its retiring (time, devices due, the run's
  code, going on). `Em::ir_len`, `JIT_PHASE`.
- Measured, `lazy`, every step compiled in each corpus run (a run that
  goes round logs its steps twice):
  - One Must Fall, 5,499 steps: 572 IR instructions a step: gate 126
    (22%), fetch 4, semantics 351 (61%), retiring 91 (16%). Lemmings,
    912 steps: 637: gate 213 (33%), fetch 7, semantics 321, retiring 96.
  - By instruction (One Must Fall; gate, semantics, retiring):
    `MOV r8, rm8` 725 a step (154, 439, 128), 9% of all IR; `MOV r32,
    rm32` 820 (260, 433, 122); `MOV rm32, r32` 706 (92, 515, 97); `Jcc`
    330 (29, 246, 53), 6%; `ALU r32, rm32` 295 (29, 212, 51); `PUSH
    r32` 1,027 (258, 644, 122); `LES` 1,455; `MOVS` 2,500 to 2,700
    (the gate 900 to 1,050: its repeat's own).
    Lemmings: `SHL/SHR rm8, 1` 2,083 (to video memory: 903, 1,083,
    88), 16% of its IR; `INC r16` 424 (38, 382, 2); `LOOP` 334 (0, 43,
    290).
  - So: a memory operand is some 430 to 550 IR instructions (the
    segment's check, the address, the regions, the time). An
    instruction that only reads a flag is 250 to 380: `INC r16` keeps
    CF, and reading CF with the lazy record's tag not known emits the
    whole of `AluFlags_8`, `_16` and `_32` (every flag of every
    operation) under a test of the tag, to take one bit of one of
    them. A run's first step carries the interrupt recognition and its
    exits: a run of one `INC r32` is 1,892 IR instructions, one of one
    `Jcc` 2,481, in 244 blocks, with 34 loads and 20 stores of the
    128-bit time.
  - Building twice (a run that goes round): 45 of 69 compiles, 0.5 ms
    a step built against 0.3: a tenth of all compile time. As designed
    (the second build is what lets the loop keep what it knows).
- Exactness: unchanged.
- Outcome: the log kept (f84fa3c). The open leads say what it points at.

### 2026-11-15: dead trials pruned; flag reads as calls

- Idea, the second first: a flag read with the lazy record's tag
  unknown emits every unit that may have written the flags (what a
  compiled step is made of): make the read a fn, which the JIT inlines
  where what it knows folds it and calls where not (`try_inline`).
- Found on the way: `try_inline` emits the fn in line up to its budget
  (400 IR instructions) behind `brif 1`, and when it comes out too big
  sets the constant to 0 and emits the call: the trial stays in the
  function. With its optimiser off Cranelift does not fold the branch,
  and compiles the trial.
- Change kept: `sink::prune`, before the other passes: a `brif` on a
  constant becomes a jump, and the blocks nothing reaches leave the
  layout (`MACHINE_JIT_NO_PRUNE` leaves them, to compare; the engine's
  stats count what is in the layout, and what was pruned).
- Measured. One Must Fall to 400 M instructions from power-on, `lazy`,
  230 compiles: 1,387 K IR instructions and 7.29 MB of code without,
  1,185 K and 6.38 MB with (275 K pruned); the run's host instructions
  110.63 G and 107.35 G (3.0%); the same memory and time at the end.
  The corpus (`corpus_bench.py --profiles lazy`): Jetpack 0.719 to
  0.699 G an emulated second, Lemmings 0.491 to 0.480, One Must Fall
  0.972 to 0.944.
- Change not kept: `lazy.rs` makes each field of a lazy view a fn
  (`EFLAGS_lazy_CF()`...) and a read its call; the generator outlines
  them whatever their size and gives their trials a budget of their own
  (`JIT_TRIAL_READER`). Same run: at a budget of 400 nothing changes
  (a read inlined is under 400: none was ever called); at 200, 100 and
  60: 107.12, 107.02 and 106.95 G (0.4% at best), 1,172 K IR
  instructions (1%); at 30 the folded reads are called too: 110.22 G,
  and another run (5 more compiles, another memory at the end: under
  `lazy`, what is inlined moves where devices are caught up).
  So flag reads are not where the IR is: `INC`'s 382 and `Jcc`'s 246
  were read off single steps, not measured.
- Exactness: the pruned code never ran.
- Outcome: the pruning kept (defc118); the readers not
  (`experiments/2026-11-15-lazy-readers.patch`). Next, IR attributed to
  the fns that emit it rather than guessed from instructions' totals.

### 2026-11-15: the IR by the fn that emits it

- Why: two guesses at where a step's IR comes from were wrong (the
  flag reads; building twice). Counted instead.
- Change: a log, no behaviour. With `MACHINE_JIT_ATTR` set the emitter
  charges each IR instruction to the innermost scope open
  (`Em::scope_enter`: every lowered fn and unit names itself; a step's
  gate, fetch, own part and retiring; a cold path's stores, constants
  apart from values); a trial of inlining that fails is charged to
  `(failed trial) <fn>` and taken back from the scopes it passed
  through; only a run's last build counts. The engine prints the
  totals as it is dropped (`machine-jit/src/attr.rs`).
- Measured, `lazy`, each corpus run from power-on.
  One Must Fall (720 M instructions, 3,737 steps compiled, 2.18 M IR
  instructions emitted): `fn translate` 18% (1,931 times, 201 each: the
  segment check before a memory access, its two faults each a way out);
  a cold path's stores: constants 11.5% (121,526 stores: an exit puts
  back some 35 to 45 fields the step set to constants, and a run of 6
  instructions has 21 exits), values 4%; failed trials of `interrupt`
  7.5% and `real_interrupt` 5.1% (698 and 660 emitted each time, at
  every run's first step, and thrown away); a step's retiring 7%;
  `effective_address` 4%; `in_segment` 3%; the three `AluFlags` units
  5% together.
  Lemmings (300 M, 581 steps, 386 K): failed trials of
  `real_interrupt` 20%; `translate` 12%; constants 11%; retiring 7%.
  In one run looked at whole (6 instructions, 1,640 IR instructions
  as compiled): 877 in cold blocks.
- Outcome: the log kept (02b6b82).

### 2026-11-15: a fault leaves the run; hopeless trials not tried

- Idea: a fault is rare, and until a step has stored something or
  called out, the machine is as it was when the step began but for
  what the code holds in host values. So the code need not deliver the
  fault: it can leave the run as it stood at the step's start, the
  step not made, and the interpreter makes the step and finds the
  fault. Every such fault of a step goes to one block, where each had
  a way out of its own (a call, and the stores of all that is owed).
- Change: `Em::step_body_begin` (past a step's gate: what is known and
  owed, the clock's variables, where the IR stands) and `Em::raise_or`:
  a lowered `raise` asks whether any block on a way from there to here
  has a store or a call; if none, it jumps to the step's leaving block
  (made at the first such raise: the state as it stood, `tr_on`
  cleared, the step not made); else it raises as before.
  `MACHINE_JIT_NO_BAIL` raises always, to compare.
  And `Em::try_inline_of`: a fn whose trials have come out too big 16
  times and never fit is not tried again but once in 64 calls.
- Measured. One Must Fall to 400 M instructions, `lazy`, 230 compiles,
  the same memory and time at the end each time: 107.35 G host
  instructions before; 106.84 G with the trials skipped (the code the
  same; 176 K IR instructions pruned where 275 K were); 103.06 G with
  faults leaving too: 934 K IR instructions where 1,187 K, 4.91 MB of
  code where 6.46 MB.
  The corpus (`corpus_bench.py --profiles lazy`, G host instructions an
  emulated second): Jetpack 0.699 to 0.693, Lemmings 0.480 to 0.468,
  One Must Fall 0.944 to 0.902. Since yesterday's 0.719, 0.491, 0.972:
  3.6%, 4.7%, 7.2%.
- Exactness: kept. A new test takes the path: `mov ax, [FFFFh]` 300
  times in a compiled loop (`vga_test.rs`), the same registers, memory,
  time and steps as stepping, under `reference`, `emulate`, `trace` and
  `jit`. The corpus: `jit` equals `emulate` from all 36 states; every
  claim kept. The full round passes.
- Outcome: kept (02b6b82).

### 2026-11-15: the gate leaves the run; a way out stores less

- Idea: the IR by fn (above) left a cold path's stores of constants
  (11%) and the gate's own ways out. Both are what a step's prologue
  is: the interpreter's `step` sets the latches and the step's counts
  before anything reads them, and looks at the reset line, shut down,
  the boundary fn and halted itself. So what the gate finds can leave
  the run where the step began, as a fault now does, for the
  interpreter to find again; and no way out of the run need store what
  the next prologue sets.
- Change. The gate: `Em::step_body_begin` once more, before the
  prologue's stores; the reset line's, shut down's and halted's ways
  out through `raise_or` / `Em::exit_if_before`; and within the
  boundary fn (`Em::gate_calls_leave`) a call leaves instead of being
  made: for the 386 the acknowledge, so nothing of an interrupt's
  delivery is emitted (nor tried in line: the failed trials of
  `interrupt` went with it). Only when the board answers the first
  extern fn the boundary fn calls from a field (`jit_ext`): where it
  is itself a call every gated step would leave.
  The ways out: `Em::dead_at_exit` (the latches, `known_opcode`,
  `cycles`, `prefix_cycles`, `entry_cycles`, `fetched`, `win_len`,
  `accesses`): `exit` and `finish` drop what is owed of them before
  they store. A call within the run is given them as before.
- Measured. One Must Fall to 400 M instructions from power-on, the
  same memory and time at the end in every row.
  `lazy` (events at a run's entry): 103.06 G host instructions; the
  gate leaving: 101.41 G, 848 K IR instructions where 934 K (41 K
  pruned where 176 K); the ways out storing less: 100.63 G, 782 K,
  4.22 MB of code where 4.91 MB.
  `jit` (a gate every step): 168.33 G with nothing leaving
  (`MACHINE_JIT_NO_BAIL`), 2,398 K IR instructions, 13.4 MB;
  147.87 G with faults and the gate leaving, 1,615 K; 146.17 G with
  the ways out storing less, 1,472 K, 8.2 MB: a compile 4.4 s in all
  where 7.8 s.
  The corpus (G host instructions an emulated second): `lazy` Jetpack
  0.693 to 0.682, Lemmings 0.468 to 0.460, One Must Fall 0.902 to
  0.881 (since the 14th: 0.719, 0.491, 0.972: 5%, 6%, 9%). `jit`,
  measured here for the first time: 0.819, 0.662, 1.304.
- Exactness: kept. The corpus: `jit` equals `emulate` from all 36
  states, every claim kept; the full round passes (the AT's boots
  under every profile take interrupts, halts and resets through the
  gate; the fault test of the last entry).
- Outcome: kept (ec72a50).

### 2026-11-15: `HOT` measured again

- Why: `HOT` (entries before a run is compiled) was found right at
  16,384 when a compile cost 16 ms (2026-11-14, a run's count kept);
  a compile is now about 12 ms, a quarter less IR.
- Measured (`MACHINE_JIT_HOT`, `corpus_bench.py --profiles lazy`, G
  host instructions an emulated second; Jetpack, Lemmings, One Must
  Fall): 4,096: 0.767, 0.504, 0.954. 8,192: 0.706, 0.483, 0.905.
  11,585: 0.689, 0.463, 0.880. 16,384: 0.682, 0.460, 0.881. 23,170:
  0.676, 0.451, 0.880. 32,768: 0.698, 0.455, 0.929.
- Outcome: left at 16,384 (no change, no patch). The low is broad,
  11,585 to 23,170 within 2%, and has not moved down: 8,192 costs 3 to
  5% where it cost 5 to 7%. A compile is still too dear for a run to
  be compiled much sooner; 23,170 is 1% better here and would keep a
  machine cold longer.

### 2026-11-15: ways out shared; calls that store less

- Why: the IR by fn again, after the faults and the gate (One Must
  Fall, 720 M): under `lazy` 1.40 M emitted, a cold path's stores 22%
  of it (constants 15%), retiring 7%, `translate` 6% where it was 18%;
  under `jit` 2.15 M, a cold path's stores 33%, retiring 18%. By where
  they are (`attr::enter_in`: "cold stores of constants in <scope>"):
  under `jit` the retiring's cold paths 16% (the devices due, checked
  after every step: a call, the run's code checked, a way out), the
  gate's 10%.
- Three changes tried.
  Ways out shared (kept): `Em::exit` keys each way out by whether the
  step is made and what is owed (each field, its constant or host
  value, the bits written into it); one with a key seen since the step
  (or its own part) began jumps to that one's block. (A host value
  both owe is defined before both.)
  The retiring's calls touching only what they touch (not kept): the
  devices' catch-up as `call_touching` over the board, the code check
  as `call_reading` over the board and the trace core's fields.
  The same calls storing all but what a step's prologue sets
  (`Em::call_aside`, kept): those fields stay owed, and a way out
  drops them.
- Measured. One Must Fall to 400 M instructions, IR instructions and
  host instructions, `lazy` then `jit`:
  before: 782 K, 100.63 G; 1,472 K, 146.17 G.
  Ways out shared: 764 K, 100.10 G; 1,468 K, 146.14 G.
  Calls touching: 834 K, 105.70 G; 1,636 K, 170.65 G, and under `lazy`
  another memory and time at the end (not looked into: it went).
  Calls aside (with the ways out shared): 741 K, 100.12 G; 1,367 K,
  145.41 G. The same memory and time at the end as before, both.
  The corpus (G an emulated second; Jetpack, Lemmings, One Must Fall):
  `lazy` 0.682, 0.460, 0.881 to 0.680, 0.463, 0.877; `jit` 0.819,
  0.662, 1.304 to 0.813, 0.651, 1.297.
- What the one not kept shows: a call that stores everything owed is
  what makes the ways out after it cost nothing; leaving fields owed
  across it moves their stores to each of those, and there are more of
  them.
- Exactness: kept (the corpus: `jit` equals `emulate` from all 36
  states, every claim kept; the full round).
- Outcome: the first and third kept (23bdd46); the second not
  (`experiments/2026-11-15-retiring-calls-touching.patch`). The cold
  IR that is left costs a compile and nothing warm: 5 to 7% less of it
  was half a percent of a run. A compile is 11 ms under `lazy`.

### 2026-11-15: where the host's instructions go; quick hashes

- Why: the IR has been trimmed as far as it pays (ways out shared);
  what the host runs, warm, had not been looked at by part since the
  12th.
- Change: a report and a hasher. `I386::trace_report(top)` /
  `System::trace_report` (the harness prints it with `PLAY_TRACES`):
  the runs kept, by entries at their start times their length, which
  are compiled, how often each was recorded again (`Trace::seen`,
  `again`, kept through a re-record). And the emitter's hash maps
  (fields by offset and type, host values, blocks) take `QuickHash`, a
  multiply and a rotate a word, for the standard SipHash.
- Measured, `lazy`, perf by symbol over the last 20 to 40% of each
  corpus run (shares of host instructions):
  One Must Fall's menu: compiled code 49%, compiling 16%, the
  dispatcher 12% and the interpreter's fns 8% (steps not compiled),
  devices 12%, shims 2%. Its intro: compiling 25%, interpreter 21%,
  dispatcher 18%, compiled code 21%, devices 11%.
  Lemmings: compiled code 49%, devices 26% (`Vga::fn_write_byte` 10%,
  `catch_up_vga` 7%), the shims of memory and port accesses 15%,
  dispatcher 4%, compiling 3%. Jetpack: compiled code 43%, devices
  28% (`catch_up_opl` 5%, `catch_up_pit` 4%, `catch_up_vga` 4%),
  dispatcher 12%, interpreter 7%, shims 6%, compiling 3%.
  With nothing compiled (`MACHINE_JIT_HOT` out of reach) `jit_burst`
  is 33% of One Must Fall: it holds the replay loop, a step's prologue
  and tail in line. So "the dispatcher" above is mostly steps not
  compiled, not the going from one compiled run to the next.
  The runs (One Must Fall to 360 M): 7,125 kept; 43% of the steps their
  entries stand for are in runs not compiled, many of 40 to 64
  instructions entered 11,000 to 15,000 times; and of those compiled
  many were entered 16,400 to 16,900 times: compiled, then hardly
  used. A flat profile: thousands of runs, each a little.
- Tried on that:
  the threshold by a run's length (a compile is so much and so much an
  instruction; what it saves, so much an instruction an entry): not
  kept, slower at each of four settings (the table);
  the single-pass register allocator: Cranelift 43% quicker, the code
  77% bigger, the run 9% slower: not adopted;
  the quick hash: kept. The compile's own profile then: regalloc2's
  backtracking allocator the most (13% of a run compiled at 512
  entries), allocation and copying 10% (the emitter's states cloned at
  every branch, and Cranelift's own), the emitter's joins (`enter_pads`)
  3.4%, `sink::uses_of` 1.8%.
- Measured, the quick hash: One Must Fall to 400 M, 230 compiles, the
  same code and the same end: building 1,032 ms to 826; 100.13 G host
  instructions to 97.59 G. The corpus (G an emulated second; Jetpack,
  Lemmings, One Must Fall): `lazy` 0.680, 0.463, 0.877 to 0.672,
  0.458, 0.855; `jit` 0.813, 0.651, 1.297 to 0.800, 0.643, 1.262.
- Exactness: kept (the corpus, every claim; the full round).
- Outcome: the report and the hasher kept (5c094d9).

### 2026-11-15: joins that changed nothing

- Why: the compile's profile after the quick hash: Cranelift's
  register allocator 27% of compiling, the rest of Cranelift 23%,
  allocation and copying 21%, the emitter 12% (its joins, `Em::enter`,
  5%), maps 6%, `sink` 5%.
- Change: `enter_pads` first asks whether every branch left what is
  known, what is owed and the bits written as they were before the
  branch (a value chosen, a flag worked out: most joins). Then each
  branch jumps to the join with nothing stored and nothing passed, and
  the join knows what was known before: what the general way finds by
  searching the owed fields of each branch against the others'.
- Measured: One Must Fall to 400 M, `lazy`, 230 compiles, the IR and
  the code the same to the instruction and the byte, the same end:
  building 826 ms to 791; 97.59 G host instructions to 97.03 G. The
  corpus (G an emulated second; Jetpack, Lemmings, One Must Fall):
  `lazy` 0.672, 0.458, 0.855 to 0.671, 0.457, 0.851; `jit` 0.800,
  0.643, 1.262 to 0.798, 0.642, 1.255.
- Also looked at: Cranelift 0.137 keeps the register allocator's
  working memory in the context between compiles (0.124, pinned here,
  allocates it each time). It needs rustc 1.97; the tree builds with
  1.90. Not changed.
- Exactness: the same code.
- Outcome: kept (e5fb0c9). `research/wasm-jit/README.md` goes in with
  it: what a JIT core for WebAssembly can be.

### 2026-11-16: time in 64 bits

- Why: the time was a 128-bit count of the finest unit all the system's
  clocks share (on the 386 AT 1/1.3e23 s: the crystal, the processor's
  25 MHz, two dot clocks, the RTC's 32.768 kHz...), of which 64 bits
  last 141 microseconds. Every device's catch-up divided and
  multiplied in 128 bits, the devices' deadline was compared in 128,
  the interpreter and the replay loop added in 128 a step, compiled
  code multiplied into 128 on every way out. And WebAssembly has no
  128-bit integers.
- Idea: nothing moves time but the processor's clock and the buses'
  (a step's cycles, a transaction's); devices are caught up to it. So
  the time is always a whole number of the longest unit of which those
  clocks are whole numbers (here one 25 MHz cycle: 64 bits of it last
  23,000 years). A clock that only ticks a device is a ratio `p / q`
  of that unit (the 25.175 MHz dot clock 1000/1007, the timer's
  15000000/715909, the RTC's 390625/512), and its ticks in `d` units
  are `(d * q + rem) / p` with the remainder kept: the same ticks at
  the same cycles, nothing rounded.
- Change: `system::time_unit` (the unit, and each clock's period as a
  ratio; an error if a ratio passes 32 bits); `clock::Time = u64`,
  `clock::C<n>` for a whole period and `clock::R<n>` for any;
  `ticks_in` and `ticks_due` in place of `div_time`; a remainder
  beside each tick mark (`Marks::rem_*`); `port.clocks(n)` by the
  ratio; the JIT's `Clock` and the board's interface to it in 64 bits
  (no multiply into 128 on a way out, no division for the ticks left
  when the unit is the processor's cycle). `BASE_NUM / BASE_DEN` is the
  new unit. Two board tests asked for the timer's period as a number of
  units; they take the ratio.
  And the corpus's tool: the states kept from a run before were taken
  for this build's when their fingerprints were the manifest's, so a
  changed generator "recorded" the old ones and then could not load
  them. They now carry a stamp of the deriving profile's crate, the
  harness, the run and the media, and are derived again when it
  differs.
- Measured. `reference`, Lemmings to 100 M instructions: the same
  frame and memory, the time 261,857,286 where it was that times the
  unit. `lazy`, to 300 M and 400 M: Lemmings 42.42 G host instructions
  to 38.96 G, One Must Fall 97.02 G to 90.26 G, the same frame, memory
  and time.
  The corpus (G an emulated second; Jetpack, Lemmings, One Must Fall):
  `lazy` 0.671, 0.457, 0.851 to 0.624, 0.418, 0.791 (7 to 9%); `jit`
  0.798, 0.642, 1.255 to 0.734, 0.576, 1.138 (8 to 10%); `reference`,
  measured for the first time, 2.796, 1.775, 3.688.
  The old windows (AMI's BIOS, each game's menu or attract mode,
  undrawn), `lazy`: Lemmings 0.301 G, Jetpack 0.592, One Must Fall
  0.496, where they were 0.348, 0.661, 0.578 on the 13th and `blocks`
  was 0.81, 1.16, 0.78 on the 10th. DOSBox 0.74-3 there (as measured
  on the 10th, one frame in 11 drawn): dynamic 0.19, 0.22, 0.21;
  normal 0.32, 0.41, 0.58.
- Exactness: kept. A saved state is another (the time, the marks'
  remainders), so the corpus's 36 fingerprints are recorded again; they
  derive the same twice; `jit` equals `emulate` from all of them and
  every claim is kept. The full round passes.
- Outcome: kept (3491f54).

### 2026-11-16: approximate timing over `lazy`

- Idea: `lazy` keeps the fetch's exact timing (which code units the
  prefetch buffer holds, a step); `timing: approximate`, a knob there
  already, charges a fetch as if every unit were fetched in turn.
  DOSBox keeps no such time at all.
- Change: a profile `quick` on the 386 AT (`lazy` and `timing:
  approximate`), with a contract against `lazy`, and in the AT's tests.
- Measured first, by the windows' host instructions an emulated second
  (AMI's BIOS, undrawn): Lemmings 0.300 G to 0.240, Jetpack 0.592 to
  0.448, One Must Fall 0.495 to 0.342: a fifth to a third less, which
  I took for the profile's gain and set beside DOSBox's figures at the
  old rate.
- Measured again by `compare_games.py`, which says how many guest
  instructions an emulated second holds and sets DOSBox's cycles to
  match: under `quick` 2.06, 2.52 and 3.36 M where `lazy` runs 2.57,
  3.49 and 5.37 M. A fetch charged in full takes longer, so the
  machine is a slower 386 and does less in a second. A guest
  instruction costs what it did: 116, 181, 99 host instructions (not
  drawing) where `lazy` has 116, 169, 95; over the corpus 164, 132,
  180 where `lazy` has 142, 129, 177. DOSBox's dynamic core at the same
  rates: 0.15, 0.17, 0.14 G, so `quick` is 1.6, 2.6 and 2.4 times it,
  as `lazy` is at its own rate.
  What it gives up, from the corpus's states (2 M steps each): the
  same samples; the FM's output equal but for 3 chunks in Jetpack; a
  frame within 739 cells of 43,200 of one at most two frames away;
  memory and time other.
- Outcome: not kept (`experiments/2026-11-16-quick-profile.patch`). The
  fetch's bookkeeping is not what a step costs. A figure in host
  instructions an emulated second compares two builds only when both
  run the same guest instructions in it: host instructions a guest
  instruction is the figure to chase, and `compare_games.py`'s table
  (which gives both) the one to read.
- Kept from it: `dosbox_bench.py` gives DOSBox copies of the disk
  images. Jetpack writes its floppy under DOSBox, and the built image
  was no longer the bytes the corpus names (its hash said so).

### 2026-11-16: devices up to a time behind

- Why: warm, a quarter of Lemmings and of Jetpack is devices
  (2026-11-15), and after time went to 64 bits the catch-ups
  themselves still lead: `catch_up_vga` 10% of Lemmings (every write
  to a VGA register and every status read brings both dot clocks up to
  the present first; Lemmings writes a register every few
  instructions as it draws), `catch_up_opl`, `catch_up_pit` and
  `catch_up_vga` 5% each of Jetpack. `devices: lazy` skips the
  catch-up only where the handler and the ticks do not meet (video
  memory); a register write always meets them. DOSBox applies a
  register write as it comes and draws by the line.
- Change: `devices: lazy(<time>)` (SPEC 12): before a transaction, the
  responder is caught up only if it was last caught up at least so long
  ago (`sig.now - marks.<its tick mark> >= T`; the mark is when it was
  last caught up since time went to 64 bits). The board's own sync
  (what is due) is as it was. A profile `coarse` on the 386 AT: `lazy`
  with `lazy(10 us)`.
- Measured (`hg.sh`, then `compare_games.py`: free ROMs, each game's
  window, not drawing; host instructions a guest instruction, the
  guest's rate 2.57, 3.49 and 5.37 M a second throughout).
  By the time allowed: none (`lazy`) 116.0, 169.5, 94.5; 2 us: 110.8,
  163.1, 99.4; 10 us: 107.0, 149.7, 92.1; 30 us: 106.0, 148.9, 93.7
  (Lemmings, Jetpack, One Must Fall; One Must Fall's spread is its
  runs', not the setting's).
  `coarse` beside `lazy` and DOSBox 0.74-3 (`compare_games.py
  --profiles coarse,lazy --free-roms --reps 1`): 107, 150, 92 against
  116, 169, 95; DOSBox normal 116, 113, 105; dynamic 63, 59, 35.
  Drawing every frame, G host instructions an emulated second: 0.48,
  0.63, 0.56 against `lazy`'s 0.50, 0.70, 0.58 and the dynamic core's
  0.39, 0.35, 0.33.
  The corpus: 128.6, 141.7, 177.4 host instructions a guest
  instruction to 122.2, 134.5, 174.9 (Lemmings, Jetpack, One Must
  Fall).
- What it gives up, from the corpus's 36 states, 2 M steps each,
  against `lazy`: the same samples and the same FM output; pictures:
  Lemmings 10 of 487 frames differ, 73 cells of 43,200 at most,
  Jetpack 3 of 419, 32 cells, One Must Fall none; memory and time
  differ in some stretches of the first two (a counter read a little
  stale), not in One Must Fall. `coarse` claims: over a run nothing;
  from a shared state, `sound: equal; fm: equal; picture: within 96
  cells shifted 2`.
  Not tried: a program that waits on a status pulse shorter than the
  time (horizontal retrace is 10 us or so wide) would see it less
  surely.
- Exactness: the exact profiles and `lazy` are untouched (the corpus:
  every claim kept; the full round, `coarse` among the AT's boots).
- Outcome: kept (138a43c).

### 2026-11-16: a guest instruction's host instructions, by where

- Why: against DOSBox's dynamic core `coarse` is 1.7, 2.5 and 2.6
  times (107, 150, 92 host instructions a guest instruction against
  63, 59, 35). Where the difference is, before another knob.
- Change: the JIT core's dispatcher counts the steps compiled code
  made and its entries, the steps made one at a time, and the steps
  replayed (`tr_stat` 8 to 11, with `System::trace_counts`).
  `bench/i386/window.sh` gives a build's host instructions a guest
  instruction over a game's window, with the guest's rate.
- Measured, `coarse`, each game's window (free ROMs, not drawing).
  Steps: Jetpack 404 M compiled in 27.7 M entries (15 a run), 13 M
  replayed, 1.2 M one at a time; Lemmings 126 M in 1.0 M entries (127 a
  run), 2.5 M, 0.3 M; One Must Fall 420 M in 16.3 M (26 a run), 8.1 M,
  1.2 M. So 96.5, 97.8 and 97.8% of steps are compiled.
  Host instructions a guest instruction, by symbol:
  Lemmings 107: compiled code 47; the VGA's model 19 (`fn_write_byte`
  11, `fn_read_byte` 4.5); shims from compiled code 16 (a byte of
  video memory read or written, a port read); the dispatcher 8;
  interpreter 7; compiling 6.
  Jetpack 150: compiled code 66; the dispatcher 23 (`jit_burst` 18,
  the key's comparison 2.7); devices caught up and synced 16
  (`catch_up_opl` 7, `catch_up_pit` 4); the devices' models 13 (the FM
  chip's samples 8); interpreter 12 (far returns, the steps replayed);
  shims 9 (a port read 6); the bus 6; compiling 5.
  One Must Fall 92: compiled code 49; the dispatcher 14; devices
  caught up and synced 10 (`catch_up_dma` 4); compiling 9; interpreter
  6.
  The dispatcher a time it is entered: some 270 host instructions (18
  a guest instruction, 15 steps a run, in Jetpack): spread over the
  loop around it, the link followed, the run entered, what is done
  after (no one line; a build with line tables says so).
  The segment check (`translate` returning `seg.base + off`, in a copy
  of the description): 107, 150, 92 to 104, 142, 87.
- Outcome: the counts and the script kept (c594ee3). The segment check
  as a knob is not built: 3 to 5%, and a description would have to say
  which of its checks a profile may leave out.
  What the figures say: the compiled code alone costs what DOSBox
  costs in all, so it has to shrink (what a step retires, the checks);
  and outside it the dispatcher is the most in two games of three: a
  run that goes to the next without leaving compiled code (open leads).

### 2026-11-16: runs chained by a shim

- Idea: the dispatcher is 23 of Jetpack's 150 host instructions a guest
  instruction and a run is 15 steps, so some 270 host instructions a
  trip (the last entry); a run that goes to the next in compiled code
  saves the loop around the dispatcher and its way in and out.
- Change: at a run's last step, when the processor runs and no device
  is due, compiled code calls `jit_chain_c(made)`: the board's key
  looked at, the link followed (`jit_follow`), the steps left, the next
  run's code unwritten (`jit_code_ok`), as `jit_burst` and `jit_enter`
  do; it answers the code's address, which the run calls
  (`Em::call_code`), adding the steps it made to its own. At most 32
  deep. `MACHINE_JIT_NO_CHAIN`: the shim answers 0.
- Measured. It works: in Jetpack to 200 M instructions 1.36 M of the
  2.53 M entries into compiled code are chained (140 K refused: no
  link), and under `jit` the memory and the time at the end are the
  same chained or not (Jetpack to 200 M, One Must Fall to 400 M).
  Under `coarse` One Must Fall ends otherwise (the devices are caught
  up where the dispatcher is passed; an approximate profile's runs are
  not the same runs).
  But, `coarse`, each game's window, host instructions a guest
  instruction: chained 109.6, 158.1, 100.4 (Lemmings, Jetpack, One
  Must Fall); the same build with the shim answering 0: 110.2, 161.2,
  98.6; the build without any of it: 107.0, 149.7, 92.1. The chain
  saves 2% in Jetpack and costs 2% in One Must Fall, and having it at
  every run's end costs 3 to 7% whether it is taken or not (the
  devices asked, a call that stores all that is owed, more to
  compile).
- What was wrong in the idea: `jit_burst`'s 18 host instructions a
  guest instruction are not 270 a trip. The replay loop and a step's
  prologue and tail are in line in it, and 3% of Jetpack's steps are
  replayed at some hundreds of host instructions each: most of
  `jit_burst` is those, as it was with nothing compiled (2026-11-15).
  The trip itself is the link followed and the run entered, which the
  shim does again.
- Outcome: not kept (`experiments/2026-11-16-chain-by-shim.patch`).
  The lead is taken back: what is left around compiled code in Jetpack
  is the steps not compiled (replayed: 3% of them, a sixth of its host
  instructions with the interpreter's fns), not the going between
  runs.

### 2026-11-16: the steps replayed, and compiled code by a step's part

- Idea: after the chain (above), what is left is the steps not
  compiled and the compiled code itself; neither had been looked at by
  where.
- Change: `Trace.replayed` (the steps of a run the replay loop made;
  carried when a run is recorded again), and `trace_report` lists the
  runs by it. `Em::part`: a compiled step's code carries the step and
  its part (gate and checks, decode state and fetch, timing entry and
  semantics, retiring) as its source location, which `MACHINE_JIT_BIN`
  writes; `bench/jit_parts.py` gives a profile's samples by part.
- Measured, replayed (Jetpack, `coarse`, free ROMs, to 180 s): 29.1 M
  steps replayed in the 2598 runs kept; 9.7 M of them in runs since
  compiled (replayed before the 16384th entry), 1.0 M in runs not
  compiled that were recorded again. The rest are runs entered 6 to
  12 thousand times, not yet at the threshold (a lower threshold was
  measured 2026-11-15 and did not pay: a compile costs more than those
  replays).
- Measured, compiled (`perf stat` instructions:u, N steps less fewer;
  `perf record` for the parts). `bench_hot_loop` (seven 16-bit
  instructions, Board386Vga, `jit`): 45.9 host instructions a guest
  instruction, 50.7 with the first tier only. By part: retiring 13.6,
  timing and semantics 12.6, no tag (entry, ways out, what the passes
  made) 10.7, gate 8.4. `xor bx,ax` 11 each time; `mov dx,[si]` 74,
  half of it retiring. The games, `coarse`, the second half of each
  run from power-on (so with start-up; scaled to the windows' 150, 92,
  107): Jetpack semantics 27.8, no tag 17.1, retiring 15.0, gate 4.1,
  outside 85.2; One Must Fall 25.9, 8.8, 8.2, 2.4, outside 45.8;
  Lemmings 17.5, 16.5, 8.0, 2.4, fetch 7.3, outside 55.2.
- Exactness: nothing that runs is changed.
- Outcome: kept.

### 2026-11-16: what is never used taken out

- Idea: the emitter reads a bundle whole to pass it and works out
  flags the next instruction writes over; Cranelift's optimiser is off
  in the first tier, so all of it is compiled.
- Change: `sink::dce`, after `prune`: an instruction that only
  computes, or a load that cannot trap, whose results nothing uses,
  and then what only it used (`MACHINE_JIT_NO_DCE`: left in).
- Measured: the loop above: 691 of 2552 IR instructions gone, the code
  14560 to 13912 bytes, 46.3 to 45.9 host instructions a guest
  instruction (same binary, with and without). The corpus
  (`corpus_bench.py`, `coarse`, host instructions a guest instruction,
  Jetpack, Lemmings, One Must Fall): 134.5, 122.2, 174.9 before;
  134.3, 122.2, 174.7. `jit`: 0.734, 0.577, 1.136 G an emulated second
  (0.734, 0.576, 1.138).
- Exactness: exact; the corpus contracts hold for `jit`, `blocks`,
  `lazy`, `coarse`, and the round passes.
- Outcome: kept, for a tenth of a percent in the games: what was dead
  was mostly not on the path that runs.

### 2026-11-19: what the split's timing costs; the dispatcher by region

- Idea: Jetpack's hottest compiled run, the host instructions that run
  (`perf record`, `MACHINE_JIT_BIN`): 931 for 21 steps, and among them
  at each memory access the clocks of an access that crosses a dword
  (`split` in `timing.machine`: the address's low bits, the width, a
  compare, a select), the segment's limit, the region of memory, and
  at each store the bitmap of code written. A concession could say
  accesses are aligned; what it would save at most.
- Change (not kept): `split => 0`.
- Measured (`bench/i386/window.sh`, `coarse`, free ROMs, not drawing;
  both builds the same day): Lemmings 106.7 to 105.2 host instructions
  a guest instruction, Jetpack 149.2 to 146.0, One Must Fall 92.0 to
  90.3; guest instructions an emulated second 2.57, 3.49 the same,
  5.37 to 5.41 M.
- Also measured: `jit_burst` is 21.6% of Jetpack's host instructions
  from power-on to 180 s; by region of its code, half of its samples
  are in its first 190 instructions (what is done a trip: the board's
  key, the link, the run's code checked and entered), the rest spread
  over the replay loop and what a step calls. So the entry of
  2026-11-16 took back too much: a trip is some 130 host instructions
  of the 270, and Jetpack makes one every 15 steps.
- Exactness: not exact (time differs where an access is split).
- Outcome: not kept, 1.4 to 2.1% (`experiments/2026-11-19-no-split-timing.patch`).
  With the segment check (3 to 5%, 2026-11-16) the checks compiled
  code makes a memory access are worth some 5 to 7% together; no one
  of them is a knob's worth alone.

### 2026-11-19: runs chained by a cell

- Idea: a trip through the dispatcher is some 130 host instructions
  (above) and the shim of 2026-11-16 did the same work over; with what
  the dispatcher found kept, the run's end can check it in line and go.
- Change (not kept): `machine_jit::Cell`, two a slot: when the
  dispatcher enters a run from another's end (`jit_enter`), the pc, the
  run's slot, length and code, and what it held under: the runs'
  generation (`jit_gen`: a run replaced, compiled, dropped), `tr_epoch`,
  `tr_aepoch`, `tr_kepoch`, code memory's write total. A run's last
  step, the processor running and no device due: the cell at this pc,
  each of those as it was, the steps left enough, less than 32 deep,
  not in reset, nothing pending; then the run made current as
  `jit_follow` makes it and its code called (`Em::call_code`), its
  steps counted for its tier. `MACHINE_JIT_NO_CHAIN`: no cell is made.
- Measured. Exact where it must be: Jetpack to 200 M instructions, the
  memory, the frame and the time at the end the same chained or not,
  under `jit` and under `coarse`. But (`bench/i386/window.sh`,
  `coarse`), host instructions a guest instruction, chained: 110.3,
  162.1, 99.7 (Lemmings, Jetpack, One Must Fall); no cell made: 110.9,
  158.3, 97.6; the build without it, the same day: 106.7, 149.2, 92.0.
- Why: the check is what a trip is. Eleven conditions over some
  twenty-five loads, compiled by the first tier a condition at a time,
  come to about the 130 host instructions the dispatcher spends (9 a
  guest instruction more in Jetpack, a run's end every 15 steps); a
  chain taken then adds a frame and the stores on top, and is slower
  than the dispatcher's way (Jetpack 162.1 against 158.3).
- Outcome: not kept (`experiments/2026-11-19-chain-by-cell.patch`).
  A run goes on cheaply only if one comparison says it may: what
  makes a link stale (an epoch moved, code written, a run replaced)
  would have to unmake the links when it happens, not be asked at each
  use; that is another way of keeping runs, not an addition to this
  one.

### 2026-11-19: a flattened access by its place in a bus word

- Why: Lemmings' window under `coarse` is 106.7 host instructions a
  guest instruction, and by symbol (a 90 s run's samples less a 40 s
  run's) some 36% of it is video memory and the VGA's ports reached
  through shims.
- Measured first (counters in a copy of the generated crate, the
  window's 128.6 M guest instructions): 10.65 M byte reads and
  10.65 M byte writes of video memory (8.3% of instructions each), no
  other caller of the VGA's `read_byte` and `write_byte`; 7.45 M byte
  port reads (5.8%). By the samples (a fifth of them lost to
  throttling, so roughly): a write some 195 host instructions (the
  VGA's `write_byte` 140, the shim and the bus 50), a read 135 (the
  shim 76), a port read 145.
- Two ceilings, by hand in copies of the generated crate (neither
  exact): `set_planes` storing the planes only, no chunky word derived
  and no memo stamp: 106.7 to 102.1 (4.3%). Not built: the bench does
  not draw, and a chunky word derived when read would be checked at
  every read of a drawn frame. A byte access handed straight to the
  VGA with a fixed time: 106.7 to 97.9 (8.2%), the guest's rate 2.57
  to 2.67 M/s (the time too little, so somewhat less than 8.2%).
- Idea: the flattened path (`FlatCpu_atbus_vga_port`) is the model
  inlined whole: the 386's lanes (`Lanes(addr, n)`), the AT bus's two
  pairs, each asked whether its lane is the one, the waits. All of it
  depends on the address's low two bits, which are not known; with
  them constant the three lanes not used fold away.
- Change: where the board's `<space>_read`/`_write` and `_far` hand an
  access to a flattened variant, `match a & 3` and in each arm the
  same call with `(a & !3) | k`: four copies of the path, each with
  its lane known. Every flattened route and width; no `unsafe`.
- Measured (`bench/i386/window.sh`, `coarse`, free ROMs, not drawing,
  the same day): Lemmings 106.7 to 98.9 (7.3%), Jetpack 149.2 to 147.2,
  One Must Fall 92.0 to 92.0; guest instructions an emulated second
  2.57, 3.49, 5.37 M before and after. By hand for the byte routes
  only: 100.7. The corpus (`corpus_bench.py`, host instructions a
  guest instruction, Jetpack, Lemmings, One Must Fall): `coarse` 134.3,
  122.2, 174.7 to 133.4, 116.6, 174.1; `jit` 166.8, 177.5, 254.9 to
  165.9, 172.5, 254.3.
- Exactness: exact (the same path, the same time); the corpus
  contracts hold for `jit`, `blocks`, `lazy`, `coarse`, the states
  `reference` derives are those recorded, and the round passes.
- Outcome: kept.

### 2026-11-19: a port read's host instructions

- Why: after the entry above, ports read through shims are the next
  of Lemmings' device paths, and Jetpack has them too.
- Measured first (counters by port in a copy of the generated crate,
  each game's window): Lemmings 7.45 M byte reads, all of 0x3DA (the
  VGA's status: 5.8% of its guest instructions); Jetpack 21.2 M of
  0x3DA (5.1%), 8.3 M of 0x40 (the timer's counter, 2.0%) and 4.1 M
  writes of 0x43 (its latch). By symbol (`perf record` at one sample
  in 2,000,003, a run to the window's end less a run to its start;
  the totals 100.0 and 147.5 against the 98.9 and 147.2 `perf stat`
  gives), Lemmings: `jit_sp_io_read8` 5.0 host instructions a guest
  instruction, `Vga::fn_read_io` 2.0, `catch_up_vga` and `fn_advance`
  2.7: some 167 a read.
- A ceiling, by hand in a copy (not exact: a fixed time): a byte read
  of 0x3DA straight to the VGA, caught up by the same rule: Lemmings
  98.9 to 95.4 (3.5%), Jetpack 147.2 to 144.3 (2.0%), the guest's rate
  2.57 to 2.56 and 3.49 to 3.48 M/s.
- Idea (wrong): the shim's instructions are the buses and the device
  asking whose range the address is in and which register; with the
  address a constant they fold.
- Change (not kept): a flattened access to a range of fewer than 64
  addresses is `match a { ... }`, each address its own copy of the
  path.
- Measured: Lemmings 99.5, Jetpack 146.5, One Must Fall 92.0 (98.9,
  147.2, 92.0 without); the generated crate takes 5 minutes to build.
- Why: `perf annotate` of the shim as it is: 60 instructions run a
  read, already one path (five registers saved and restored, the
  devices' ranges before the VGA's, the times of the DMA's ticks, the
  VGA 10 us behind or not, the time added): no chain of questions an
  address answers. The ceiling's 3.5% is the path not taken at all,
  which only a route outside the model gives.
- Outcome: not kept (`experiments/2026-11-19-flat-by-port.patch`).
  What a status read costs beyond the shim is the VGA's own (its
  status worked out from the beam, and the VGA brought up to the time
  every seventh read or so, some 320 host instructions each).

### 2026-11-19: concessions a description names

- Why: what the quick emulators leave out is in the descriptions (a
  segment's limit checked at every access, the clocks of an access
  that crosses a dword), not in the generator: by hand in copies they
  were worth 3 to 5% and 1.4 to 2.1% (2026-11-16, above). A profile
  had no way to say a description's check may go.
- Change: `conceded("<name>")`, a bool that is a constant of the
  build (`Builtin::Conceded`: `true` or `false` in the generated Rust,
  a known value in lowered code, so what it guards is not emitted);
  `concede: <name>;` in a profile (`Profile.concede`); a profile that
  concedes a name nothing asks about does not build. On the 386:
  `translate` checks the segment unless `segment_limits`; `split` is 0
  under `aligned_time`. Profile `loose`: `coarse` with both.
- Measured (`bench/i386/window.sh`, free ROMs, not drawing), `coarse`
  to `loose`: Lemmings 98.9 to 95.0 host instructions a guest
  instruction (3.9%), Jetpack 147.2 to 136.7 (7.1%), One Must Fall
  92.0 to 84.6 (8.0%); guest instructions an emulated second 2.57 and
  3.49 M the same, 5.37 to 5.41. The corpus (`corpus_bench.py`, from
  power-on; Jetpack, Lemmings, One Must Fall): 133.4, 116.6, 174.1 to
  125.4, 112.3, 155.7.
- Exactness: `conceded` is false in every profile that does not name
  it: the corpus contracts hold as before for `jit`, `blocks`, `lazy`
  and `coarse`, the states `reference` derives are those recorded, the
  round passes. `loose` is not exact. The claim first written for it
  (as `coarse`'s own: a frame within 96 cells, the FM output equal)
  did not hold in Jetpack (a frame 130 cells off in one stretch, three
  FM entries of 1,775 other); what is claimed and holds over the
  corpus: a frame within 160 cells of one of `coarse`'s at most two
  away, the samples equal, the FM output equal but for 4 entries of a
  stretch. Which of the two concessions moves Jetpack is not measured
  apart.
- Outcome: kept. Against DOSBox's dynamic core (63, 59, 35) `loose`
  is 1.5, 2.3 and 2.4 times.

### 2026-11-19: what a route straight to a device could still save

- Why: a concession for the device path (the quick emulators hand an
  access to the device's handler; here it goes by the processor's
  bus, the bridge and the ISA bus, each as described).
- Measured, the shims as they are (`perf annotate`, Lemmings): a byte
  of video memory written runs some 22 instructions of
  `jit_sp_mem_write8` and one read 18 of `jit_sp_mem_read8` (one lane's
  path each, since the entry of a flattened access by its place); the
  time an access takes is 23 units. A byte port read runs 60 of
  `jit_sp_io_read8`.
- A ceiling by hand (not exact), both together on today's `coarse`:
  bytes of video memory and reads of 0x3DA straight to the VGA, a
  fixed time each: Lemmings 98.9 to 90.2, but the guest's rate 2.57 to
  2.67 M/s (21 units charged a memory access where the path charges
  23), so less time passes a guest instruction and the figure
  flatters; Jetpack 147.2 to 144.0, its rate the same. With the status
  port alone, the rate kept (above): 3.5% and 2.0%. What is left to a
  straight route is the port's part.
- Tried, exact: each flattened port route a fn of its own
  (`#[inline(never)]`), so the status port's path saves only its own
  registers: Lemmings 99.0, Jetpack 147.6 (98.9 and 147.2): nothing.
- Outcome: nothing kept. The buses' own share of a device access is
  now small where it is exact, and a route outside the model would
  give 3.5% and 2% for a time that is no longer the model's. What the
  device path costs now is the device: in Lemmings the VGA's
  `write_byte` 11.9 host instructions a guest instruction (some 143 a
  write, a third of it the chunky word derived at each write), its
  `read_byte` 4.7, a status read and the catch-up before it 4.7.

### 2026-11-19: the segment check alone

- Why: `loose` makes two concessions and its claim is the weaker of
  the two's; which costs what, and what each keeps.
- Change: profile `trusting`: `coarse` with `concede: segment_limits;`
  only. `loose` is `trusting` with `aligned_time`, its claim against
  `trusting`.
- Measured (`bench/i386/window.sh`), `coarse`, `trusting`, `loose`:
  Lemmings 98.9, 96.7, 95.0 host instructions a guest instruction;
  Jetpack 147.2, 139.2, 136.7; One Must Fall 92.0, 86.4, 84.6. Guest
  instructions an emulated second under `trusting` as under `coarse`
  (2.57, 3.49, 5.37 M). The corpus from power-on (Jetpack, Lemmings,
  One Must Fall): `trusting` 127.5, 113.6, 159.4 (`coarse` 133.4,
  116.6, 174.1; `loose` 125.4, 112.3, 155.7). So the check is some
  two thirds of what `loose` gains.
- Exactness, against `coarse` over the corpus's 36 stretches: every
  frame, every sample and every FM entry equal. The memory and the
  time at a stretch's end equal in all of Lemmings' and Jetpack's and
  in 10 of One Must Fall's 12. In the two others the builds stop at
  other instructions (2,008,248 and 2,015,176 of a count of
  2,000,000; 2,000,083 and 2,000,375); no #GP or #SS is taken in
  either, in the interpreter or from compiled code, and no kernel of
  a repeated string instruction stops for one; the generated crates
  differ in the check alone. Why the stop moves is not found (where
  the count of steps cuts a repeated instruction, or runs that end
  elsewhere), so the memory and the time are not claimed.
- Outcome: kept. The round passes with `trusting` among the AT's
  profiles.

### 2026-11-19: a store's code check

- Why: what compiled code does at a memory access beyond the range
  test (which chooses RAM or the bus): at a store, whether recorded
  code is written.
- A ceiling (not exact: `MACHINE_JIT_X1`, a switch in the emitter for
  the measurement, taken out): no check at a store. `loose`, the
  windows: Lemmings 95.0 to 93.4 host instructions a guest
  instruction, Jetpack 136.7 to 127.7, One Must Fall 84.6 to 79.8; the
  guest's rate the same. (A second switch, the bus units an access
  spans taken as the fewer, changed the time an access is charged: the
  guest's rate fell to 3.10 and 4.11 M/s; its figures are void.)
- Change 1: the page's word of blocks is loaded and compared with 0
  (and, for a store of more than a byte, whether it can reach the next
  page); only then, aside, which block each end is in and its bit.
  `loose`: 94.7, 134.6, 83.0.
- Tried: the step's end asks a flag (`jit_hit`, which the hit shim
  raises) and not the write counts, when its only writes are direct
  stores: 94.7, 134.7, 83.0: nothing, not kept
  (`experiments/2026-11-19-store-hit-flag.patch`). The guess (the
  counts compared at each storing step) was made from the emitter's
  text, not measured.
- Then measured, by switches in the emitter (Jetpack, `loose`): the
  hit's call left out, the tests kept: 129.4; the aside path never
  taken: 127.7; no note for the step's end: 134.6. So the call. Counted
  (a copy of the generated crate): 4.16 M stores of Jetpack's window
  (1% of its guest instructions) are into a 128-byte block that holds
  recorded code, and 2 of them write a recorded byte: the shim nearly
  always does nothing. What cost was that it was an ordinary call
  (`Em::call`): before it everything the code owes is stored and the
  time settled, at every store, hit or not.
- Change 2: the shim is called as one that touches nothing of the
  processor's (`call_reading` with no fields): what the code owes and
  knows stays so across it.
- Measured (`bench/i386/window.sh`), before and after both: `coarse`
  98.9, 147.2, 92.0 to 98.1, 144.3, 90.3; `loose` 95.0, 136.7, 84.6 to
  94.3, 130.9, 82.5; the guest's rate the same. The corpus
  (`corpus_bench.py`; Jetpack, Lemmings, One Must Fall): `coarse`
  133.4, 116.6, 174.1 to 131.7, 115.9, 171.8; `loose` 125.4, 112.3,
  155.7 to 120.9, 111.6, 153.4; `jit` 165.9, 172.5, 254.3 to 164.8,
  172.4, 256.1 (One Must Fall 0.7% more: not looked into).
- Exactness: exact. The corpus contracts hold for `jit`, `blocks`,
  `lazy`, `coarse`, `trusting`, `loose`; the round passes (run a step
  at a time with four build jobs, after the machine went down twice in
  its first step, which now builds nine AT crates; the AT's tests for
  `coarse` alone pass under a 4 GB cap in 16 s).
- Outcome: kept (48e5b70). Against DOSBox's dynamic core (63, 59, 35)
  `loose` is 1.5, 2.2 and 2.4 times.

### 2026-11-20: the calls compiled code makes, looked over

- Why: the store's hit shim (above) cost 2 to 4% for being an ordinary
  call (`Em::call`: all the code owes stored and the time settled
  before it, all it knows forgotten after) on a path that goes on.
  Which other calls are.
- Looked over (the generator's calls, and the generated crate's): the
  memory accesses by the bus, the code checks, the devices at a run's
  end and 39 outlined fns of the processor say what they touch
  (`call_touching`, `call_reading`, `call_aside`, `call_fx`); the
  faults, the interrupt's path and a step not lowered leave the run;
  a kernel of a repeated instruction needs all of it. Ordinary and
  going on: eight outlined fns with no ranges (`scas`, `lods`,
  `bit_test`, each width: in no game's profile); three of the
  board's (`intr`, `reset_line`, `acknowledge`: pure); and a port
  read or written (`jit_sp_io_read*`, `jit_sp_io_write*`): 5.8% of
  Lemmings' guest instructions and some 7% of Jetpack's.
- Change: a port's shim is called as a memory access's by the bus is:
  `call_reading` (a read) and `call_touching` (a write: the run's code
  is still checked after it, the A20 gate among what a port may move)
  with the access count and the cycles. What it reaches is the
  board's; the processor's fields the code owes and knows stay so.
- Measured (`bench/i386/window.sh`): `coarse` 98.1, 144.3, 90.3 to
  94.2, 139.7, 90.3 host instructions a guest instruction (Lemmings,
  Jetpack, One Must Fall); `loose` 94.3, 130.9, 82.5 to 90.4, 126.3,
  82.5; the guest's rate the same. The corpus (`corpus_bench.py`;
  Jetpack, Lemmings, One Must Fall): `jit` 164.8, 172.4, 256.1 to
  162.6, 169.3, 255.8; `coarse` 131.7, 115.9, 171.8 to 129.4, 113.1,
  171.5; `loose` 120.9, 111.6, 153.4 to 118.6, 108.8, 153.0.
- Exactness: exact; the corpus contracts hold for the six profiles,
  the states `reference` derives are those recorded, the round passes.
- Outcome: kept. Against DOSBox's dynamic core (63, 59, 35) `loose`
  is 1.4, 2.1 and 2.4 times.

### 2026-11-20: where One Must Fall's host instructions go

- Why: under `coarse` it had hardly moved (92 to 90.3) and is the
  furthest from DOSBox (35).
- Measured (`loose`, its window, `perf record` at one sample in
  2,000,003, a run to the window's end less a run to its start: 83.2
  by samples, 82.5 by `perf stat`): compiled code 42.0 host
  instructions a guest instruction; `jit_burst` 12.6; `catch_up_dma`
  3.9; `board_sync_due` and `board_deliver` 3.5; malloc and free some
  2.5; `jit_code_ok` 1.4; `catch_up_sb` 1.3. Steps: 432.8 M, 423.4 M
  of them compiled in 20.7 M entries (20 a run), 8.2 M replayed, 1.2 M
  one at a time.
- Why its runs end (a count in a copy of the generated crate, at each
  entry: the run before's page and the run's): 82% of entries are to
  another run of the same page, 16% to a run of another page, 2% to
  the same run. A run is one recorded path; a branch that goes the
  other way leaves it. (`trace_report` now names a run's last
  instruction.)
- The allocations: `board_deliver` took the board's edges out of
  their buffer (`mem::take`) and dropped it: a buffer freed a round and
  one allocated at the next edge. One Must Fall plays samples by DMA
  (1.6 M in the window), an edge or two each.
- Change: the round's edges are delivered from a buffer of the
  board's (`delivering`), swapped with the one they were raised in.
- Measured (`bench/i386/window.sh`): `coarse` One Must Fall 90.3 to
  88.8, `loose` 82.5 to 81.0; Jetpack and Lemmings the same (139.7 and
  94.2; 126.3 and 90.4).
- Exactness: exact (the same edges in the same order).
- Outcome: kept.

### 2026-11-20: runs chained by a stamp

- Idea: the two chains before asked at each use what makes a link
  stale; each of those is a count that only goes on (the three
  epochs, code memory's write total, and a generation for the runs
  replaced or compiled), so their sum is another whenever one is: one
  comparison. And no call from run to run: the run names the next and
  returns, and `jit_enter` enters it (the steps left, reset, a fault
  pending looked at there, in Rust).
- Change (not kept): `machine_jit::Cell` {pc, code, sum, len, slot},
  two a slot, made by `jit_enter` for the run the dispatcher came
  from. A run's last step, the processor running and no device due:
  the sum made (seven loads), the cell at this pc, the pc and the sum
  compared at once; then the run made current as `jit_follow` makes
  it and `jit_next` its code. `MACHINE_JIT_NO_CHAIN`: no cell is made.
- Measured. Exact: Jetpack to 200 M and One Must Fall to 400 M
  instructions, the memory, the frame, the time and the counts at the
  end the same chained or not, under `jit` and under `loose`. In One
  Must Fall 47.5 M of 70 M returns from compiled code name a run
  (68%), none refused for the steps left.
  `loose`, the windows, host instructions a guest instruction,
  chained; no cell made; the build without it: One Must Fall 88.3,
  84.6, 81.0; Jetpack 132.7, 131.4, 126.3; Lemmings 90.7, 92.1, 90.4.
- Why, measured: One Must Fall from power-on, by symbol, chained and
  not: `jit_burst` 25.4 and 26.9 host instructions a guest
  instruction, `jit_code_ok` 0.5 and 1.0, compiled code 44.0 and 42.5.
  47.5 M chains save the dispatcher some 2.0 a guest instruction: 50
  host instructions a chain. So a trip is some 80, not the 130 said on
  2026-11-19 (nor the 270 before): most of `jit_burst` is the steps
  replayed. And the check at a run's end is 110 IR instructions more
  a run (2,087 to 2,197; the branches and what the code owes on each
  side of them), some 75 host instructions run whether a cell is
  there or not. At 68% chained it would have to be under 34.
- Outcome: not kept (`experiments/2026-11-20-chain-by-stamp.patch`).
  Chaining is closed for runs kept this way: a trip is 4 to 7% of
  steps at 80 host instructions, 4 to 5 a guest instruction in all,
  and any check at every run's end spends most of it.

### 2026-11-20: what a step not compiled costs

- Why: `jit_burst` is mostly the replay loop (above); what a step
  costs there, and whether compiling sooner pays now.
- Measured, One Must Fall, `loose`, nothing compiled
  (`MACHINE_JIT_HOT=4000000000`), 160 s to 170 s by samples: 513 host
  instructions a guest instruction: `jit_burst` 178 (the replay loop:
  the prologue, the decode state restored, the fetch charged, the
  tail, the devices after each step), `fn_effective_address_rest` 37,
  `finish` 27, `trace_go` 22, `run_instr` 22, the board's `mem_write`
  and `mem_read` 28, memmove 12, the instructions' own fns the rest.
  A compiled step is some 45.
- So, in the windows as they run (the steps replayed and made one at
  a time: 9.4 M of One Must Fall's 432.8 M, 14.2 M of Jetpack's
  417 M, 2.8 M of Lemmings' 128.6 M; at 513 each, which is One Must
  Fall's figure): some 11 of 81, 17 of 126 and 11 of 90 host
  instructions a guest instruction: an eighth of each.
- The threshold again (`MACHINE_JIT_HOT`, `loose`, `perf stat`; the
  window, and the whole run from power-on to the window's end with
  its compiles):
  16384: One Must Fall 81.0 and 122.5 (369 compiles); Jetpack 126.3
  and 121.6 (119); Lemmings 90.4 and 112.6 (74).
  4096: 77.6 and 119.7 (657); 131.0 and 128.1 (284); 100.2 and 117.0
  (156).
  1024: 75.6 and 137.0 (1,269); 141.7 and 140.1 (560); 90.1 and 127.7
  (238).
  256: 67.5 and 169.8 (3,233); 154.7 and 165.5 (903); 86.0 and 157.7
  (400).
  From 4096 to 1024 One Must Fall compiles 612 runs more and spends
  20.9 G host instructions more: a compile costs some 30 M host
  instructions (Jetpack 16384 to 4096: 165 more, 4.7 G more: 28 M).
  A run of 20 steps saves some 9,000 an entry compiled, so it pays
  after some 3,000 entries: the threshold is about where it should be
  for this compiler.
- Outcome: nothing changed. What it says: the cost is not the
  threshold but that there are only two ways to run a step, one at
  513 host instructions and one that costs 30 M to make. DOSBox
  translates a block when it first runs, for some hundreds of host
  instructions an instruction, and never interprets. The leads: a
  replay that takes the profile's own concessions (under `sync:
  block` and `events: block` the replay loop still asks for
  interrupts and syncs the devices at every step), and a compile that
  costs a tenth.

### 2026-11-20: ours and DOSBox over five minutes

- Why: the windows are 50 to 120 emulated seconds; whether what they
  say holds over a longer run, and where the whole of it stands
  against DOSBox with the techniques side by side.
- Change: `compare_games.py --window GAME=T1:T2` (another window for a
  game). `research/versus-dosbox/README.md`: DOSBox's dynamic core's
  techniques (read in its source, 0.74-3: a block translated when it
  first runs, blocks linked and unlinked, cycles a block, memory by a
  call, a write map a code page) against ours, each with what it
  measured here.
- Measured (`compare_games.py --profiles jit,coarse,loose --free-roms
  --reps 1`, Lemmings 40 s to 340 s, Jetpack 60 s to 420 s, One Must
  Fall 160 s to 460 s; DOSBox's cycles matched to our guest
  instructions an emulated second: 2900, 4810, 5600; screenshots of
  both every 10 s: the same menus and attract loop to the end).
  Not drawing, host instructions a guest instruction: `jit` 163, 188,
  134; `coarse` 92, 129, 84; `loose` 88, 119, 77; DOSBox dynamic 63,
  58, 36; DOSBox normal 116, 112, 105.
  Drawing every frame, G host instructions an emulated second: `jit`
  0.63, 0.78, 0.79; `coarse` 0.44, 0.57, 0.52; `loose` 0.43, 0.53,
  0.49; DOSBox dynamic 0.39, 0.35, 0.33; normal 0.53, 0.55, 0.69. The
  drawing itself: ours 0.20, 0.11, 0.07; DOSBox's 0.22, 0.15, 0.13
  (from one frame in 11).
- What it says: over five minutes `loose` is 2 to 5% under its short
  windows (90.4, 126.3, 81.0), so the short windows do not flatter;
  1.4, 2.1 and 2.1 times DOSBox's dynamic core not drawing, 1.10, 1.51
  and 1.48 times drawing every frame. One run each: no spread is
  known for these figures.
- Outcome: the option and the note kept.

### 2026-11-20: the replay loop under the profile's concessions

- Idea: under `events: block` and `sync: block` compiled code asks
  for interrupts where a run is entered and syncs the devices where
  it ends; the replay loop did both at every step (178 of a replayed
  step's host instructions are the loop's own).
- A ceiling by hand first (a copy of `loose`'s generated crate: the
  prologue without the boundary past a run's first step, `after_step`
  at the last step or a fault): One Must Fall with nothing compiled,
  160 s to 170 s, `perf stat`: 449 host instructions a guest
  instruction to 421 (the 513 of the entry before was by samples, and
  too many); its window 81.0 to 74.1; Jetpack 126.3 to 125.5; Lemmings
  90.4 to 89.8.
- The window's 8.5% is not the step's 6%: the counts over One Must
  Fall's window: 423.4 M compiled steps in 20.7 M entries before,
  424.0 M in 14.6 M with it (29 steps an entry, not 20); 7,333 runs
  kept and 6,601. Read so (not shown apart): an interrupt taken in the
  middle of a run being replayed returns to a pc that starts no run,
  and a run is recorded from there, out of step with those there are.
- Change: `replay_prologue_within` (the step's state set, no reset
  line, no interrupt; shut down ends the run) past a run's first step
  when the profile has `events: block`; with `sync: block` the loop
  calls `after_step` once as it leaves the run, whichever way. Other
  profiles' replay loops (`jit`, `trace`, `approx`) are as they were.
- Measured, the windows (`bench/i386/window.sh`; One Must Fall,
  Jetpack, Lemmings): `loose` 81.0, 126.3, 90.4 to 73.7, 127.8, 89.9;
  `coarse` 88.8, 139.7, 94.2 to 87.2, 141.8, 93.8. One Must Fall 9%
  under `loose` and 1.8% under `coarse`, which run the same code but
  for a check; Jetpack 1.2 to 1.5% more. A window is one alignment of
  interrupts and runs: these do not agree with each other.
  The corpus from power-on, eleven windows a game (`corpus_bench.py`;
  Jetpack, Lemmings, One Must Fall): `coarse` 129.4, 113.1, 170.2 to
  129.3, 112.1, 166.4; `loose` 118.6, 108.8, 151.8 to 118.4, 107.8,
  149.0; `jit` 162.6, 169.3, 254.5 before and after; `blocks` 135.1,
  150.9, 181.9 with it. So 0.1 to 2.2%, each game the same way under
  both profiles: that is the figure.
- Exactness: not exact for the profiles with those concessions (an
  interrupt is taken up to a run later in replay), exact for the rest.
  The corpus contracts hold for `blocks`, `lazy`, `coarse` and
  `trusting` as written. `loose` against `trusting`: one frame of
  Jetpack 310 cells off in one stretch of twelve, over the 160 claimed:
  the claim is now within 320 cells (0.7% of the picture), and holds;
  its sound and FM claims hold as written. The round passes.
- Outcome: kept, for 1 to 2%. What it says of a first tier: making a
  replayed step cheaper by what the loop does around it gives little;
  the eighth of each game is the interpreter under it.

### 2026-11-20: a first tier of calls, its ceiling

- Idea: DOSBox translates a block when it first runs. A cheap tier
  here could be a run's instructions' own compiled fns called in a
  row (no IR to speak of), made after tens of entries, the optimising
  compile kept for what stays hot. The fns exist: a step that does not
  lower is a call of its fused step fn (`jit_step_<name>`).
- Measured (a switch in the emitter, `MACHINE_JIT_CALLS`, that sends
  every step that way; taken out after): `loose`, each game's window,
  host instructions a guest instruction, `perf stat`: One Must Fall
  427.6, Jetpack 440.7, Lemmings 394.6, where the build as it is has
  73.7, 127.9, 89.9 and a replayed step costs some 420. From power-on:
  421.1, 390.6, 323.0.
  Compiled sooner (`MACHINE_JIT_HOT=256`): One Must Fall 3,606
  compiles for 360, 426.3 from power-on for 421.1: 6.2 G host
  instructions for 3,246 compiles: 1.9 M a compile of nothing but
  calls (30 M for a lowered run).
- What it says: a fused step fn is the interpreter's step, and costs
  what a replayed step costs: the step's state set and restored, the
  fetch charged, the instruction's fn by its operands' kinds, the
  step retired. Calling them in a row saves the loop and nothing
  else. And a compile of 20 calls through Cranelift is still 1.9 M
  host instructions.
- Outcome: not kept, not built. A first tier that is worth having has
  to make code that is not the interpreter's step: per instruction,
  emitted straight to host code with the operands' kinds and the
  decode state as constants (what DOSBox's decoder does, and what the
  lowering does here at 30 M a run). That is a second emitter, not a
  reuse of what there is. The cheaper question first: why the
  interpreter's step is 420 host instructions where DOSBox's normal
  core is 105 to 116 in all.

### 2026-11-20: the interpreter's step by line; `finish` in line

- Why: a replayed step is some 420 host instructions and DOSBox's
  normal core 105 to 116 in all; what the step is made of, and what
  of it is not needed.
- Measured (One Must Fall, `loose`, `MACHINE_JIT_HOT=4000000000`, to
  170 s, `perf record` at one sample in 4,000,037; the addresses to
  source lines by `addr2line`, the generated crate having line
  tables): 420 host instructions a guest instruction: `jit_burst` 143
  (the replay loop in line), `fn_effective_address_rest` 23, `finish`
  21, `run_instr` 21, `trace_go` 20; the instructions' fns, flags and
  memory accesses the rest (some 190). Within the loop no line is
  much: the fetch charged (`mem_fetch_page`) 11, checked arithmetic
  10, the run checked 6.5, the prologue 6, each latch restored 2 to
  3; memmove 1. What was guessed (the step's state set and restored,
  records built a step) is not where it is.
- Change: `finish` is `#[inline(always)]` and returns at once where
  no fault was raised; the delivery is `finish_fault`, cold.
- Measured: a replayed step 421 to 408 (`perf stat`, 160 s to 170 s).
  The windows, `loose`: 73.7, 127.8, 89.9 to 73.5, 127.4, 89.6 (One
  Must Fall, Jetpack, Lemmings). The corpus from power-on (Jetpack,
  Lemmings, One Must Fall): `jit` 162.6, 169.3, 254.5 to 161.3, 168.4,
  252.2; `coarse` 129.3, 112.1, 166.4 to 128.5, 111.8, 164.2; `loose`
  118.4, 107.8, 149.0 to 117.6, 107.4, 146.9. `reference`, not
  measured before: 615.4, 524.4, 804.2.
- Exactness: exact; the states `reference` derives are those
  recorded, the corpus contracts hold for the six profiles, the round
  passes.
- Outcome: kept. The step is flat: some 20 to 30 host instructions
  more are there in small pieces. `research/first-tier/README.md` has
  what could run code before it is worth compiling.

### 2026-11-20: a lean replayed step, its ceiling

- Idea (`research/first-tier/README.md`, option A): keep the
  instruction's own fns and work out once, when a run is recorded,
  the half of a replayed step that makes it a step: no compile, so it
  reaches every step not compiled.
- Measured, by hand in copies of the generated crate (One Must Fall,
  `loose`, `MACHINE_JIT_HOT=4000000000`, 160 s to 170 s, `perf stat`):
  the prologue within a run without the eight latches, the decode
  record and the counts that the recorded step's values replace at
  once: 408 host instructions a guest instruction to 401, the memory
  at the end the same (5c542d0bc9c82de4). With the fetch charged at a
  run's first step only: 383; not exact (guest instructions an
  emulated second 5.42 to 5.49 M).
- What it says: 25 of 408, 6% of a replayed step, under a percent of
  a game. The step half of a replayed step is not something set up
  and torn down around the instruction; it is many things of a few
  host instructions each that the instruction's fns need as they are.
- Outcome: not built (the 7 exact ones not taken either: 0.2% of a
  game). With the tier of calls (above) this closes what can be had
  from the interpreter's step: the steps not compiled stay an eighth
  of each game unless code is made for them that is not that step.

### 2026-11-20: the emitter over a backend

- Why: the first step of `research/wasm-jit/README.md`: what `Em`
  emits to behind a trait, Cranelift's builder one implementation,
  nothing else changed; another backend (a WebAssembly writer) is
  then another implementation.
- Change: `machine-jit/src/back.rs`: `Back` (a value, a block with
  parameters, a variable, the instructions the emitter uses, a load
  and a store, a call by address, a switch, a trap; what the emitter
  asks of its own output: the counts, a value's type, a constant made
  another, whether a step has stored or called since it began), and
  `Cl`, Cranelift's `FunctionBuilder` behind it. `Em` holds `&mut dyn
  Back`; `emit.rs` names nothing of Cranelift's. `build_in` lays a
  run out in any backend; `build` is Cranelift's part of it. The
  passes over the function (`sink`) and the module stay Cranelift's.
- Measured: One Must Fall, `loose`, to 300 M instructions, before and
  after: 72 compiles, each run's IR instructions, blocks, pruned,
  dead and bytes the same, and the memory, frame and time at the end.
  The corpus from power-on (Jetpack, Lemmings, One Must Fall): `jit`
  161.3, 168.4, 252.2 to 161.4, 168.5, 252.4; `coarse` 128.5, 111.8,
  164.2 to 128.5, 111.9, 164.4; `loose` 117.6, 107.4, 146.9 to 117.6,
  107.4, 147.0: a call through the trait an instruction emitted, 0.1%
  at most.
- Exactness: exact; the corpus contracts hold for the six profiles,
  the round passes.
- Outcome: kept.

### 2026-11-20: what a compile is made of

- Why: whether Cranelift could serve a translator better, or we it.
- Measured (One Must Fall, `loose`, to 300 M, 72 compiles of 759
  steps; switches in a worktree, not kept).
  The IR by where it comes from (`MACHINE_JIT_ATTR`, as emitted,
  237 K instructions): the linear memory accesses with translation,
  paging and privilege some 26% (`lin_write<16>` 147 an access,
  `lin_read<16>` 58); the stores on ways out 11%; the ALU's flags 11%
  (70 an operation of 16 bits); a step's retiring 9.3%;
  `effective_address` 8.9% (70); failed trials under 2%.
  As compiled: 200 IR instructions and 40 blocks a guest instruction
  (5 instructions a block), 886 bytes; 35% of the IR and 16% of the
  blocks cold.
  The time: building 277 ms, our passes 79 ms, Cranelift 223 ms; of
  Cranelift's (its `timing`): register allocation 133 ms (61%), VCode
  lowering 35, emission 16.
- Tried: `regalloc_algorithm=single_pass` for the quick tier alone
  (the optimised tier as it is): `loose`, the window and from
  power-on: One Must Fall 73.6 and 115.1 to 87.0 and 130.2; Jetpack
  127.5 and 121.5 to 135.8 and 131.3; Lemmings 89.6 and 111.2 to 91.3
  and 118.1; with the threshold at 4096 and 1024 worse again. Most
  compiled steps run at the quick tier, and with 40 blocks a guest
  instruction an allocator that spills at each is dear.
- Tried: `lin_read` and `lin_write`'s page-straddling halves as fns
  of their own, called: the same IR, blocks, bytes, end and windows:
  the generator called them already. So `lin_write<16>`'s 147 is the
  common path: the range test, the store, the code check at both
  ends, the bus units' time, the bus for what is not RAM.
- What it says: Cranelift's instruction selection and emission are
  cheap; its good allocator is dear because of the shape it is given
  and its quick one makes poor code of the same shape. What would
  make a compile cheap is fewer blocks and less IR an instruction,
  which is the lowering's, not Cranelift's.

### 2026-11-21: what entering a run costs

- Why: a first tier of handlers (an instruction's code made once for
  its form, a record a step, each handler going on to the next) is
  worth building if code that leaves the machine whole at every
  instruction costs some 100 host instructions a step. A run of one
  instruction is such code, as we make it now.
- Measured (`MACHINE_GEN_STEPS`, a switch in the generator in a
  worktree; `loose`, the windows, `perf stat`, with the dispatcher's
  counts). Lemmings (the table of runs does not thrash there):
  as it is, 127 steps an entry: 89.7 host instructions a guest
  instruction; capped at 8 (9.5 an entry, going round): 121.2; at 4
  (6.3): 141.1; at 1: 404.5. They fit 87 a step and 320 an entry.
  One Must Fall and Jetpack capped: 125.9 and 147.4 at 8, 227.0 and
  198.9 at 4, 585.7 and 470.7 at 1, with runs replaced by the hundred
  thousand (16,384 slots) and, in One Must Fall at 1, a third of the
  steps made one at a time: not figures for the fit.
- At one step an entry, Lemmings, by where (`perf record`,
  `jit_parts.py`): compiled code 169 host instructions an entry: the
  instruction's timing and semantics 29, its gate 29, its retiring 59
  (a run's last step: the devices asked, going round, the ways out),
  entry and ways out 44, the fetch 8. `jit_burst` 159, by line no one
  thing: the link followed some 30, the instruction last made copied
  into `last` 13, the code's page 7, the devices asked 6, the tier's
  count, the counts.
- What it says of the handlers: as we make a run, the instruction is
  29 of 330: a handler would have to do without the gate, the last
  step's retiring and the dispatcher, which is all of what a run's
  boundary is here; the premise does not hold for code made this way.
- What it says of the games as they run: an entry costs some 320 host
  instructions (more than the 80 a chain was found to save: that was
  the dispatcher's saving net of the chain's own cost, with the
  compiled side's 130 paid either way). At 30 steps an entry (One Must
  Fall) that is some 11 of 74 host instructions a guest instruction;
  at 13 (Jetpack) 25 of 128; at 127 (Lemmings) 2.5 of 90. Jetpack's
  runs are short: a run that went on through a branch's other way
  would enter less often (2026-11-11, superblocks, not kept then: to
  be read again with this figure).

### 2026-11-21: an entry's parts, looked at

- Why: an entry is some 320 host instructions (above), a fifth of
  Jetpack; what of it could go exactly.
- Looked at (Lemmings, `loose`, runs of one instruction, the host
  code that runs by samples): the gate some 30 host instructions, ten
  tests each a load and a branch (the run's epoch and pc, three words
  of things pending, reset, halted, shut down, the interrupt flag and
  line); the function's entry and ways out some 44 (five registers
  and a frame saved and restored, the clock started and settled, the
  switch on the entry); the last step's retiring 40 to 60 (the devices
  asked, going round, the state stored). One thing odd: in a `dec`
  the carry is read from the flags' record twice in one step, some 25
  host instructions each time (seen where a run begins with the flags
  in the machine, not within a long run).
  `jit_burst` by line: the link followed some 30, the instruction
  last made copied 13, the rest in threes and fives.
- Tried: `jit_follow` with the run before looked at once (it was
  indexed three times and its links searched by an iterator): capped
  at 1, Lemmings 404.6 for 404.5; the windows 73.5, 127.6, 89.6 for
  73.5, 127.4, 89.6: the compiler had it already. Taken back.
- Kept: `MACHINE_GEN_STEPS` (the generator: runs of at most so many
  instructions), by which an entry's cost is measured.
- What it says: an entry is flat as the step and the dispatcher were.
  What is left to try, each a change of its own and none over a
  twentieth of an entry: one flag for the gate's ten tests, the
  instruction last made resolved when it is asked for, the carry read
  once. Together perhaps 40 of 320: 2% of Jetpack. Entering less
  often is the larger half: runs that go on through a branch's other
  way (2026-11-11's own conclusion).

### 2026-11-21: a WebAssembly backend, its first form

- Why: the second step of `research/wasm-jit/README.md`, now that the
  emitter is over a backend (2026-11-20).
- Change: `machine-jit/src/wasm.rs`, `Wasm: Back`. A run's function is
  recorded as blocks of simple instructions and written as one
  module's bytes: it imports the emulator's memory and its table of
  functions (`env.memory`, `env.table`) and exports the run
  (`run: (machine: i32, from: i32) -> i32`). A value is a local; `I8`
  and `I16` are `i32`s kept zero-extended (cut after what can carry
  out, sign-extended before what is signed); `I64` is `i64`; a run
  that needs an `I128` is not written (`finish` is None). A block's
  parameters are locals set by who jumps to it (all read, then all
  set). A shim is called through the table by its index. Control is
  the first form that can be right without knowing the shape: every
  block an arm of one `br_table` in a loop, a jump setting the label
  and going round. `compile_wasm` is `Engine::compile_with`'s like
  (the run built again with what it knows going round).
- Tested: the emitter's tests' `run_t` makes each run by both
  backends; the module is validated (`wasmparser`) and run in an
  interpreter (`wasmi`, both test-only) on the same machine's bytes;
  the steps made and the machine after must be Cranelift's. 25 of the
  28 runs are so compared (branches joined, loops within a step, going
  round, narrow arithmetic, shifts, the clock); 3 call a host fn by
  its address and are not.
- Not yet: the shape (nested blocks and loops from the control flow,
  which is reducible: the dispatch loop is slow code and deep: a block
  nests in all after it); `I128`; anything that runs it (the generated
  crate for `wasm32`, the pointers' width in the lowering, a host that
  makes a module of the bytes and puts its function in the table).
  No figure of speed means anything before the first of these.
- Outcome: kept, as the base to build on.

### 2026-11-21: the WebAssembly backend's control flow, by its shape

- Why: the first form (every block an arm of one `br_table` in a
  loop) is right for any flow and poor for all: a branch a block, and
  a block nested in every block after it.
- Change (`wasm.rs`, `Shape`, `Writer::tree`): the blocks' reverse
  postorder, immediate dominators (Cooper, Harvey and Kennedy), which
  blocks several forward jumps reach and which are jumped back to.
  Written as Ramsey's "Beyond Relooper" writes it: a block and what it
  dominates; a block reached by one jump where that jump is; one
  reached by several after a `block` they `br` out of (the later in
  reverse postorder the further out); one jumped back to within a
  `loop`. A conditional jump is a `br_if` where it is a branch that
  passes nothing, else an `if` around the smaller arm with the other
  after its `end`, so the nesting does not grow along the path that
  runs. A flow that is not reducible is written by a label, as before.
- Tested: `run_t` asserts every run's flow has a shape; the 25 runs
  compared are valid and give Cranelift's steps and machine.
- Outcome: kept.

### 2026-11-21: the 386 AT under Node

- Why: the WebAssembly backend makes modules nothing runs; first the
  machine itself has to run there, the interpreter alone.
- Change: the `wasm32-unknown-unknown` target installed for the
  toolchain (1.90). `targets/i386/at386_wasm.rs`: the AT without a
  harness of the host's: the ROMs and disks handed over as bytes, so
  many instructions run, the instructions made, the time and a hash
  of `System::save_state` answered; for `wasm32` through exports
  (`at_alloc`, `at_new`, `at_run`, `at_now`, `at_state_hash`), natively
  as a program printing the same line. `bench/wasm/build.sh PROFILE`
  generates the crate and builds both; `bench/wasm/run.mjs` drives the
  module under Node. (The exports take addresses in the module's
  memory: `unsafe`, in a harness as in a test.)
- Measured: `reference` builds for `wasm32` as generated, nothing
  changed. The free ROMs, Lemmings' disk, from power-on: at 20 M
  instructions the time 69448184 and the state 31fd4ecdf7cd145d by
  both; at 100 M 261857286 and 21e1f27d0a4b88c1 by both. Wall time
  for 100 M: 3.0 s under Node 22 (33 M instructions a second), 2.0 s
  natively (50 M): the module at two thirds of native.
- Exactness: the saved state is every register, memory and device:
  the same hash is the same machine.
- Outcome: kept. Next: a profile with the JIT core for `wasm32`
  (`machine-jit` without Cranelift there, the pointers' width in the
  lowering, a host that makes a module of a run's bytes and puts its
  function in the table).

### 2026-11-21: the JIT core under Node

- Why: the machine runs under Node by its interpreter (above); now
  with runs compiled to WebAssembly.
- Change. `machine-jit`: Cranelift is a dependency of the targets
  that are not `wasm32` (`back::Cl`, `sink`, the native `Engine` and
  its `build` are theirs); for `wasm32`, `wasm_engine.rs`: an `Engine`
  of the same face that writes a run with `compile_wasm` and hands
  the bytes to the host: imports `env.machine_jit_install(bytes, len)
  -> index` and `env.machine_jit_clear()`. `bench/wasm/run.mjs` is the
  host: the bytes made a module, linked to the emulator's memory and
  its table of functions (exported and growable:
  `--export-table --growable-table`), `run` put in the table, its
  index answered (a function's address there). The generator: the
  board's host pointers (`jit_ptrs`) are `u64`s on every target (the
  lowering reads them so; as `usize`s they were 4 bytes each on
  `wasm32`).
- Found on the way (`MACHINE_JIT_WASM_CHECK`: the native engine writes
  each run as WebAssembly too and says what it could not): 74 of
  Jetpack's first 100 runs were refused for a 128-bit variable:
  `AluFlags`'s `let msb = W - 1`, a local of no stated width, only
  ever a constant. Change: `Em::local` declares the backend's
  variable when the local first holds a value that is not known
  (`var_of`); a local only ever a constant has none. After: 100 of
  100 written in Jetpack, 75 of 75 in Lemmings (to 400 M). What is
  still refused: `double_shift` (SHLD, SHRD: 96 bits in a `u128`).
- Measured (`bench/wasm/build.sh jit`; free ROMs, from power-on, 400 M
  instructions; the native program and `node run.mjs`): Lemmings: the
  time 3148967667, the state b53bff7ae906728c by both; Jetpack
  2179873674, af69ad88098a6b88; One Must Fall 3200360470,
  82ec953957f9d554. Runs installed 75, 100, 79; none refused by the
  host. Wall time under Node 22: 9.2, 11.6, 22.5 s; natively 5.6, 5.7,
  10.2 s (one run each). With most runs refused (before the local's
  change) Lemmings took 24.3 s.
- Exactness: the saved state is the whole machine: the same hash is
  the same machine, to 400 M instructions in three games. Natively
  (the local's change and the pointers' width): the corpus contracts
  hold for the six profiles, the states `reference` derives are those
  recorded, the round passes; the corpus from power-on (Jetpack,
  Lemmings, One Must Fall): `jit` 161.4, 168.5, 252.4 to 161.0, 168.2,
  251.2; `coarse` 128.5, 111.9, 164.4 to 128.2, 111.5, 163.3; `loose`
  117.6, 107.4, 147.0 to 117.3, 107.1, 146.1 (the variables and their
  zeroes not made).
- Outcome: kept. Not yet: `coarse` and `loose` under Node, the corpus
  there, where Node's time goes (the interpreter at two thirds of
  native, the runs' code, the modules made), a threshold of its own.

### 2026-11-21: `coarse` and `loose` under Node

- Why: `jit` runs under Node as it does natively (above); the
  profiles with concessions next.
- Measured first (`bench/wasm/build.sh`, 400 M instructions from
  power-on, the native program and Node): `coarse` the same time and
  saved state in the three games. `loose` the same in Lemmings and
  other in Jetpack and One Must Fall.
- Found (bisected by the state's hash to instruction 98,859,907 of
  Jetpack; `at386_wasm.rs` now says where the processor is, the
  devices' deadline, the bulk repeat's notes and the dispatcher's
  counts: `AT386_PLACE`): a `rep movsw` with 255 words left, compiled
  by both, its kernel making the same 228; then natively the other 27
  one by one, 80 units past the devices' deadline; under Node 7, to
  the deadline exactly. No run refused; the kernel's arithmetic the
  same; the native passes and tiers the same either way.
- Why: the emitter sizes a trial of inlining by the backend's count
  of instructions (`Back::num_insts`). `Wasm` counted a variable
  defined or used as one; Cranelift counts neither. So a fn in the
  loop's body was inlined by one and called by the other. The same
  machine in an exact profile; but a call has the emitter work the
  ticks left before the deadline out again, and code in line does
  not: with the call the loop saw the deadline, without it it did not.
- Change: `Wasm::push` counts as Cranelift counts. What the emitter
  asks of a backend to decide by must be the same from every backend.
- Measured after: `jit`, `coarse` and `loose`, the three games: the
  time and the state the native program's in all nine. Wall time
  under Node 22 and natively (one run each; Lemmings, Jetpack, One
  Must Fall): `jit` 9.9, 12.2, 23.2 s and 5.6, 5.7, 10.2; `coarse`
  6.1, 9.0, 12.1 and 3.4, 4.7, 6.9; `loose` 5.6, 7.9, 9.4 and 3.3,
  4.3, 5.1. Runs installed 75 to 100, none refused.
- Also found, not changed here: after a bulk kernel the compiled code
  adds the kernel's time to the time field and does not take it from
  the ticks left, so the elements after it can run past the devices'
  deadline by as much (natively, in every profile with `repeat:
  bulk`). To be changed and measured by itself.
- Outcome: kept.

### 2026-11-21: the deadline after a bulk kernel

- Why: found on 2026-11-21 (`coarse` and `loose` under Node): after a
  kernel of a repeated string instruction the compiled code adds the
  kernel's elements' time to the time field and leaves the ticks left
  before the devices' deadline as they were, too many by that time:
  the elements after the kernel's, made one by one "until a device is
  due", could run past it by as much (80 units in the case found).
- Change: `Em::clock_again` (the field holds what is owed, the ticks
  left worked out from it), called by the generated code after it
  adds the kernel's time. Profiles with `repeat: bulk` only (`blocks`,
  `lazy`, `coarse`, `trusting`, `loose`).
- Measured: the windows (`bench/i386/window.sh`; One Must Fall,
  Jetpack, Lemmings): `coarse` 86.7, 141.0, 93.4; `loose` 74.1, 127.3,
  89.5 (no figures of the same day before: within half a percent of
  the last). The corpus from power-on (`corpus_bench.py`; Jetpack,
  Lemmings, One Must Fall): `jit` 161.0, 168.2, 251.2 before and
  after; `coarse` 128.2, 111.5, 163.3 to 128.2, 111.6, 161.9; `loose`
  117.3, 107.1, 146.1 to 117.3, 107.1, 141.7; `blocks` 134.0, 150.3,
  177.8 with it (135.1, 150.9, 181.9 on 2026-11-20, other changes
  between).
- Exactness: a profile's own concession kept more closely (a device
  due is seen when it is due). The corpus contracts hold for the six
  profiles as written; the states `reference` derives are those
  recorded; the round passes. Under Node (`bench/wasm`, 400 M
  instructions from power-on, three games): `coarse` and `loose` give
  the native program's time and saved state.
- Outcome: kept.

### 2026-11-21: where Node's time goes, and the threshold there

- Why: under Node the host compiles a run's module; if a module is
  cheap to make, a run could be compiled after far fewer entries
  there than natively (where a compile is some 30 M host
  instructions).
- Change: `jit_set_hot(entries)` in the generated machine (a host
  with no environment says the threshold by it, before anything
  runs; `MACHINE_JIT_HOT` as before where there is one);
  `at386_wasm.rs` exports it (`at_set_hot`; `AT386_HOT` for
  `run.mjs` and the native program alike); `run.mjs` times the
  modules it makes and counts their bytes.
- Measured (`loose`, free ROMs, 600 M instructions from power-on,
  wall time, one run each, natively and under Node 22; the runs
  compiled under Node):
  One Must Fall: 16384: 8.3 and 11.6 s (90 runs); 4096: 6.8 and 12.4
  (153); 1024: 7.8 and 14.8 (303); 256: 11.2 and 18.5 (446); 64: 14.0
  and 25.5 (853).
  Jetpack: 16384: 7.4 and 11.0 (105); 4096: 6.6 and 12.0 (231); 1024:
  9.1 and 14.2 (421); 256: 10.2 and 21.2 (757); 64: 15.0 and 28.9
  (1,162).
  The saved state's hash the same natively and under Node in all ten.
  A module made and put in the table: 0.65 to 1.6 ms a run (58 ms in
  all at 16384, 1.1 and 1.9 s at 64), 20 to 33 KB a run.
- Under Node by where (`node --cpu-prof`, One Must Fall at 16384,
  12.4 s): the runner's `run` (the dispatcher, the replay loop and
  the devices' sync in line in it) 36%; the runs' code
  (`wasm-function[0]` of each module) 27%; the VGA's `write_byte`
  10%; `jit_sp_mem_write16` 3.5%; the rest under 2% each.
- What it says: making a module is not what a compile costs there
  either: at 64 entries One Must Fall takes 14 s more and the modules
  1.1 s of it; the rest is the emitter building the run and writing
  it (itself WebAssembly there) and the runs running in the host's
  first tier. The threshold stays. And under Node the runs' code is a
  quarter of the time: what is slower than natively is mostly the
  Rust around it.
- Exactness: the setter changes nothing unless called; the corpus
  contracts hold for the six profiles and the round passes.
- Outcome: kept.

### 2026-11-21: the corpus under Node

- Why: the module under Node had been compared with the native
  program at one point a run from power-on; the corpus is the test
  the profiles' contracts are checked by.
- How: the native program is what `machine conform --corpus` checks
  the contracts on. So the module need only be shown to do as the
  native program does on every stretch, in all an observer sees: then
  what holds of one holds of the other.
- Change: `at386_wasm.rs`: `resume` (the machine from a saved state,
  observing, drawing every frame) and `observed` (FNV-1a of
  `observe_run`'s bytes: what `machine conform` compares profiles
  by); both targets, and the saved state written out
  (`AT386_SAVE`). `machine-runtime`: `observe::Run::bytes` (the file's
  bytes; `write` writes them). `bench/wasm/corpus.sh PROFILE...`: for
  each manifest's media, stretch and states, both programs; the lines
  they print must be the same.
- A mistake on the way: the native program gathered the observations
  and then hashed the state, `run.mjs` the other way round; the
  states were said to differ. Their bytes were the same: gathering
  the observations changes what the state holds. Both now take the
  state first.
- Measured: `jit`, `coarse`, `loose`: 36 stretches of 36 the same
  natively and under Node (12 states of each of Lemmings, Jetpack and
  One Must Fall; a stretch 2 M instructions): the instructions made,
  the time, the saved state's hash and the observations' hash.
- Exactness: with the runs from power-on (400 M and 600 M
  instructions, five thresholds), the module is the native program's
  machine in these profiles. Not built for `wasm32`: `blocks`, `lazy`,
  `trusting`. Natively the contracts hold and the round passes
  (`Run::bytes`).
- Outcome: kept.

### 2026-11-21: a page

- Why: the machine runs under Node as it does natively; the first
  thing to look at.
- Change: `at386_wasm.rs` exports what a page needs: `at_run_ms` (so
  much emulated time), `at_seconds`, `at_key` (a set-1 code),
  `at_draw`, the picture (`at_frame`, its width and height,
  `at_frames`). `bench/wasm/page`: `emu.js` (the module as an object:
  run, keys, the picture as RGBA; the JIT core's host side, a run's
  module made and installed synchronously; a keyboard event's `code`
  as set-1 codes); `worker.js` (the emulator in a worker: emulated
  time as the clock passes, at most 50 ms at once; a frame posted when
  the VGA has drawn one; keys taken); `index.html` and `main.js` (a
  module and a disk chosen, a canvas, a line of status); `serve.sh`
  (a directory of links to the page, the modules and the media,
  served on localhost by Python); `smoke.mjs` (the same `emu.js`
  driven from Node, keys at their times, the last picture written).
  No sound. A worker, because a page's main thread may not make a
  module synchronously.
- Measured (`smoke.mjs`, Node 22, `loose`, free ROMs, 16 ms slices,
  drawing every frame, one run each): Lemmings to 60 s emulated in
  5.0 s (12 times real time; 46 M instructions a second; 4,649
  frames; 68 runs compiled); One Must Fall to 100 s in 15.2 s (6.6
  times; 29 M a second; 228 runs) with Enter at 45 s, and in 7.7 s
  without it. The pictures looked at: Lemmings' menu; One Must Fall's
  main menu with the key and its launcher's without: the key arrives.
- Not tested: the page in a browser (none here): the worker's
  messages, the canvas, the keyboard's focus.
- Outcome: kept.

### 2026-11-21: how many runs the WebAssembly writer refuses

- Why: the writer does not write a 128-bit value (`SHLD`, `SHRD`, the
  wide divides): a run that needs one is refused and stays with the
  interpreter under WebAssembly. Before writing them (an `I128` as two
  `i64`s through every operation), how many runs that is.
- Measured (`MACHINE_JIT_WASM_CHECK`, the native `loose`, free ROMs,
  600 M instructions from power-on; each run compiled is written by
  the writer too and what it needs said): Lemmings 95 runs of 95
  written, Jetpack 105 of 105, One Must Fall 90 of 90.
- Outcome: nothing changed. No run that gets hot in these games needs
  a 128-bit value (since a local's variable is declared only when
  used, 2026-11-21); writing them would gain nothing here. To be done
  when a program is found that refuses runs: the check says so.

### 2026-11-22: how compiled runs are left, and what follows

- Why: an entry into a compiled run is some 320 host instructions
  (2026-11-20). Before a run is given another shape (both ways of a
  branch in one run), how many entries that could take away: how runs
  are left, and where to.
- How: the generated `loose` crate with its dispatcher counting
  (`experiments/2026-11-22-how-runs-are-left.patch`): at each return
  from a run, whether at its end, at a step within it whose branch
  went another way (a side exit), or stopped; the instruction left
  at; whether what follows is a compiled run, and by what pc. A run to
  600 M instructions less one to 300 M (the boot is not in it); host
  instructions of the same window by `perf stat` of the build without
  the counting.
- Measured (Lemmings, Jetpack, One Must Fall):
  entries 2.47, 20.65, 13.36 M; host instructions 26.5, 34.4, 39.8 G
  (88.5, 114.5, 132.5 a guest instruction); so entries at 320 are 3.0,
  19.2, 10.8% of the window.
  What follows is a compiled run in 96 to 100% of each kind that
  counts; a way out leads to one pc in 99 to 100% (to two in what is
  left). Stopped within a run: 0, 0, 45.
  Steps an entry: at the end 125, 20, 20; at a side exit 10, 4.7, 25.
  Jetpack: a `ret` within a run 26% of entries (one routine, two
  callers in turn: the run goes through the `ret` to the caller it was
  recorded with), a near call at a run's end 26%, a far call 14%, a
  far return 14%, a `jcc` within a run 14% (97% of them the way out
  its run takes more than half the time).
  One Must Fall: a `jcc` within a run 39% (56% of them over half of
  their run's entries), a run ending at an `inc` 30% and at an ALU
  instruction 11% (straight on into another run), a `jcc` at the end
  9%.
  Lemmings: a `loop` at the end 50%, a run ending at `cli` 35%.
  Runs at the 64-step cap: none of these but one (1% of One Must
  Fall).
- What it says: almost the whole pool can be reached: no share of it
  is interrupts or jumps to many places. And the runs are short (3 to
  21 steps) not for the cap but because a recording stops where a
  compiled run starts (`jit_lookup` closes it), so hot code is cut
  where the first runs happened to begin, and a routine's return is
  recorded into one caller. Three things, by size: runs that end
  straight on into another, or at a call into one (Jetpack 40%, One
  Must Fall 41%, Lemmings 35%); returns to a caller not the recorded
  one (Jetpack 26%); a branch that goes both ways (One Must Fall some
  17%, Jetpack little). The first two are how runs are recorded, not
  what a run can hold.
- Outcome: measured. Next: a recording that goes on through a
  compiled run's start.

### 2026-11-22: longer runs, by recording through other runs' starts

- Why: entries into compiled runs are 3, 19 and 11% of the games'
  windows, and runs are short because a recording stops where a run
  already starts (the entry before).
- Three forms, each a switch at generation (`MACHINE_GEN_THROUGH`),
  all measured by the corpus benchmark (`loose`; host instructions a
  guest instruction; Jetpack, Lemmings, One Must Fall; 117.3, 107.1,
  141.7 without):
  1. Every recording goes on through another run's start (to the cap,
     the page's end, a step already in it): 113.8, 106.8, 169.1
     (`coarse` 128.2, 111.5, 161.9 to 123.0, 111.1, 191.2). One Must
     Fall to 600 M instructions: entries 20.4 M to 13.2 M, but steps
     replayed 80 M to 127 M: a run not hot enough to compile now
     replays up to 64 steps of code that ran compiled.
  2. A run recorded again, so, when it is first compiled (the run it
     was kept if the new one is shorter; a run recorded again not
     recorded over, or a loop goes cold for ever: first tried without,
     260 to 470): 110.6, 109.1, 145.5 (`coarse` 121.4, 113.4, 174.0).
     One Must Fall to 600 M: entries 20.4 M to 11.3 M, steps replayed
     and compiles as before (79 M; 243 for 234). In play better (One
     Must Fall's last three windows 74, 80, 77 to 72, 77, 71; Jetpack's
     dearest 131, 122, 203 to 110, 107, 170), loading worse: 300 M to
     360 M of One Must Fall, 10.7 G host instructions to 12.2 G: the
     compiles there 34 of 575 steps in 267 ms to 41 of 1,341 steps in
     557 ms, the entries saved 0.9 M (0.3 G). A step more in a run is
     some 2 M host instructions to compile. With runs capped at 32:
     111.7, 108.6, 146.3; at 20: 116.1, 110.3, 151.3.
  3. A compiled run recorded again when its code has made N steps a
     step (two compiles for such a run): N 20,000: 129.5, 111.3, 153.6;
     100,000: 111.9, 110.4, 143.3; 500,000: 126.9, 108.2, 141.8;
     2,000,000: 118.1, 107.5, 142.3. Not monotonic: at 20,000 and
     500,000 four of Jetpack's windows are 30 to 60% dearer (99, 163,
     70, 113 to 139, 189, 116, 145), at 100,000 they are not. Not run
     down; the likely cause is that the new recording is one sample of
     the path, and where it takes the less usual way the run is left
     early for code that has no run and is replayed until hot.
- Exactness: not looked at (nothing kept).
- Outcome: not kept. The entries can be taken away (35 to 44% of them
  by this alone), and Jetpack gains 5% and up to 16% in play; but a
  longer run is paid for at compile, and where the code is new
  (loading) or the entries few (Lemmings) that is a loss; and a run
  recorded once more is as much at the mercy of when it is recorded
  as the first. What this needs is what the first tier needed: a
  compile that costs a tenth of what it does.

### 2026-11-22: a compile by function

- Why: a compile's cost stands in the way of three things (code not
  yet compiled, longer runs, a lower threshold under Node), and half
  of it is ours.
- Measured (`perf record`, the native `loose`, One Must Fall to 400 M
  with `AT386_HOT=64`: 851 compiles, some 60% of the run): of a
  compile, regalloc2 a quarter, the rest of Cranelift 22%, `malloc`
  and `free` 16%, `machine_jit::emit` 14% (`enter_pads` 5.5% of a
  compile, the largest fn of ours), `std`'s collections and iterators
  10%, `machine_jit::sink` 6%, `memmove` 4%.
- Tried: jemalloc for glibc's allocator (`LD_PRELOAD`): 97.13 G host
  instructions to 95.76 G at 64 entries, 56.47 G to 56.38 G at 16384.
- What it says: flat. Every part goes with the IR a guest instruction
  makes (200 instructions, 40 blocks: 2026-11-20); there is no fn to
  take out. Left there.

### 2026-11-23: the VGA's plain chain-4 write

- Why: `Vga::write_byte` was 13% of One Must Fall's host instructions
  (`loose`, 400 M from power-on; 10% under Node): every byte a program
  writes goes through the planar write (the modes, the rotation, the
  function, set/reset, the bit mask), and every plane word stored made
  the 16-colour chunky word again (four loads of `spread`).
- Change (`targets/pc/vga.machine`): `derived plain4` (chain-4, write
  mode 0, no rotation or function, no set/reset enabled, the bit mask
  all ones): then a byte written is stored in its plane word and no
  more. And `chunky` is a memory the model keeps, not a derived one:
  kept as planes are written out of chain-4, left alone in chain-4
  (256 colours draw from the planes), and made again from the planes
  when a sequencer write leaves chain-4. The plane word stored in line
  in both ways (a fn for it cost Lemmings 0.8%).
- Not kept, on the way: a flag for a stale `chunky`, made good before
  a line is drawn. In `render` it is refused (a `memo fn` writes what
  it reads). Before `render`, in `advance`: One Must Fall 54.86 G to
  70.64 G: a write that writes state the beam's tick reads has the
  device caught up before it, at every byte
  (`experiments/2026-11-22-chunky-stale-flag.patch`).
- Measured (`perf stat`, `loose`, 400 M instructions from power-on):
  One Must Fall 56.47 G to 54.86 G with `plain4` alone, 52.21 G with
  both (7.5%); Lemmings 40.11 G to 40.30 G (two tests more a byte
  written). The corpus from power-on, host instructions a guest
  instruction (Jetpack, Lemmings, One Must Fall): `jit` 161.5, 169.3,
  251.7 to 161.3, 169.8, 248.8; `coarse` 128.6, 112.1, 162.3 to 128.3,
  112.6, 159.3; `loose` 117.7, 107.7, 142.1 to 117.5, 108.1, 139.1.
  (The first 400 M of One Must Fall are its intro and loading screens;
  the corpus's windows go on into play.)
- Exactness: the machine's: with `plain4` alone the saved state at
  400 M is the one before but for the flag's byte. The corpus's
  states are recorded again (their bytes hold `chunky` and the flag);
  the six profiles keep their contracts in every stretch; the round
  passes.
- Outcome: kept (b5e4705).

### 2026-11-24: where a game's host instructions go in play; compiled code by scope

- Why: to close on DOSBox (36 to 58 host instructions a guest
  instruction in these games) the place to look is where ours go once
  a game runs, not from power-on (the boot is a tenth of 600 M
  instructions and none of it compiled).
- Measured (`perf record`, the native `loose`, a run to 600 M less
  one to 300 M, by symbol; host instructions a guest instruction; One
  Must Fall and Jetpack): all 118.5 and 114.6; compiled runs 72.6 and
  55.0; the VGA 13.1 and 6.7; the dispatcher, the replay loop and the
  interpreter in line 9.9 and 15.3; the memory helpers and the bus 9.1
  and 1.0; the processor's fns called (far calls and returns) 5.4 and
  14.3; the board and the other devices 0.2 and 17.4; compiling 4.8
  and 2.4.
- So compiled code is half to three fifths, and more by itself than
  all DOSBox spends; compiling is 2 to 5% in play.
- Tool: `MACHINE_JIT_SCOPES`: a compiled step's code carries the
  innermost scope it was emitted in (`Em::scope_enter`: a lowered fn
  or unit) with its step and part, in the source location's bits from
  12 up; `MACHINE_JIT_BIN` writes the names; `bench/jit_scopes.py`
  gives a profile's samples by scope. Nothing changes unless it is
  set.
- By scope (the same windows): One Must Fall, 70.5 compiled: no tag
  28.2, a step's retiring 10.8, `lin_write<16>` 9.2, `lin_read<16>`
  5.8, the gate 3.3, `cpl` 2.3, a step's own 2.0. Jetpack, 52.1: no
  tag 14.0, retiring 11.0, `lin_read<16>` 5.2, the gate 3.8, a
  step's own 3.4, `cpl` 3.1, `lin_write<16>` 2.9.
- What has no tag, in One Must Fall: one run of one instruction (a
  `rep movsw` going round, the program's copy routine) is 44% of its
  compiled code. Its IR: the element's end is a join of 33 parameters
  that two ways reach: the element made in line, which knows 17 of
  them as constants (the decode state) and has the rest as values,
  and the kernel's call (`repeat: bulk`), cold, after which nothing is
  known and all 33 are loaded. So every element made in line makes 17
  constants and moves 33 values, between stack slots at the quick
  tier, for a way that is taken once an entry.

### 2026-11-24: a repeat's kernel leaves the run

- Change (`gen/jit.rs`): after the kernel's call the run is left, the
  element made (`Em::exit`); the dispatcher comes back to the
  instruction for what is left of the repeat. A kernel that made
  nothing is held (`jit_bulk_hold`, the instruction's address) and not
  asked again while that repeat goes on; the hold is let go where the
  repeat's loop is left. Only where the devices are synced as a run
  returns (`sync: block` and after): `jit` as it was.
- On the way, not kept:
  1. The run left, nothing held: One Must Fall to 600 M, `loose`,
     75.74 G to 77.77 G: a copy to video memory asks its kernel, which
     can make nothing, every few elements, and leaves each time.
  2. Held by the instruction's address until another's kernel is
     asked (one slot): `loose` 72.28 G, but `coarse` over the corpus
     159.3 to 168.3.
  3. Held by address in 16 slots, forgotten every 65,536 entries:
     `loose` 86.1 G, `coarse` 94.4 G to 123.5 G; and the same when only
     a kernel that says its element does not reach direct memory is
     held. The kernels are asked some 32,000 times in the 600 M
     (`Stos<16>` 6,000 for 56.8 M elements, `Movs<16>` 2,500 for 83 K,
     62 of them not to direct memory): it was not the asking. The one
     run (the copy routine) went from 15.6 G to 26.6 G: the same
     instruction copies to video memory and to memory by turns, and
     held by its address it lost the kernel for both
     (`experiments/2026-11-24-kernel-skipped-by-address.patch`).
- Measured, as kept (`perf stat`, 600 M from power-on): One Must Fall
  `loose` 75.74 G to 72.38 G, `coarse` 94.36 G to 92.47 G; Jetpack
  `loose` 66.51 G to 66.27 G; Lemmings `loose` 58.50 G to 58.52 G.
  The corpus (Jetpack, Lemmings, One Must Fall): `jit` 161.3, 169.8,
  248.8 as before; `coarse` 128.3, 112.6, 159.3 to 126.8, 112.9,
  157.5; `loose` 117.5, 108.1, 139.1 to 117.1, 108.0, 135.3.
- Exactness: `jit` the same code. The others leave a run where they
  did not: the six profiles keep their contracts in every stretch;
  the round passes.
- Outcome: kept (be89a30). A way that calls out and comes back makes the
  way beside it pass what it knew: to be looked for elsewhere with the
  scopes.

### 2026-11-24: a kernel's write to a device

- Why: after the entry before, One Must Fall's copy routine going
  round an element at a time was still 38% of its compiled code: its
  copies to video memory are not the kernel's (`rt::bulk` moves data
  through direct memory only), and an element made by compiled code
  is some 160 blocks: two addresses with their checks, a read, a
  write with its range and code tests, the bus's time, three
  registers moved, the deadline, the retiring.
- Change: `rt::bulk::Element::far_poke` and `far`: a fill's or a
  copy's write where `cost` says it is not direct memory is made by
  the bus (`mem_write_far`, as compiled code's own such write), where
  the element says it may be (`jit_bulk_far`, set by the JIT core's
  shim while its kernel runs: the interpreter's kernels as they
  were). `far_block`: a copy's reads from the cells of the one direct
  memory that holds them, each period's writes checked still not
  direct, then made in order. The shim takes what the bus charged
  from the periods' time (`jit_bulk_dt`). SPEC 11.2.
- Measured (`perf stat`, `loose`, 600 M from power-on): One Must Fall
  72.38 G; by the kernel's element-by-element loop 69.75 G (the loop,
  `direct_peek`, `direct_cost` and `far_poke` 23% of the run: wide
  arithmetic and the general accessors an element); by `far_block`
  62.87 G (13.1%). Jetpack 66.27 G to 66.20 G, Lemmings 58.52 G the
  same. The saved state and the time at the end the same as before in
  all three. The corpus (Jetpack, Lemmings, One Must Fall): `jit`
  161.3, 169.7, 248.8 as before; `coarse` 126.8, 112.9, 157.5 to
  126.7, 112.9, 151.9; `loose` 117.1, 108.0, 135.3 to 117.0, 108.0,
  132.9.
- Exactness: `jit` the same code. The writes of a block are not each
  at their own tick (the block ends before the devices' deadline, as
  any kernel's): the six profiles keep their contracts in every
  stretch, the picture's among them; the runtime's kernel tests and
  the round pass.
- Outcome: kept (6a54491). With the two entries before, One Must Fall's
  first 600 M under `loose`: 75.74 G to 62.87 G; over the corpus 139.1
  to 132.9.

### 2026-11-25: the privilege level only under paging; a repeat's loop that was not made

- Why: by scope, `cpl` was 2.3 to 3.4 host instructions a guest
  instruction in compiled code and 4% of the IR: every access of a
  program's works out whether it is a user's (`cpl() == 3`) for
  `page`, which asks only under paging.
- Change (`targets/i386/i386.machine`): `user_access()`, `CR0.PG == 1
  && cpl() == 3`, where `seg_read`, `seg_write` and the stack's said
  `cpl() == 3`. CR0 is one of the registers a run is compiled for:
  without paging the level is never worked out. The machine's in
  every profile; the saved state as it was.
- Measured, that alone (`loose`, 600 M from power-on): One Must Fall
  62.96 G to 60.92 G, Jetpack 66.28 G to 64.16 G, Lemmings 58.59 G to
  57.14 G, the saved state and the time the same; the IR compiled
  232.5 K to 221.1 K, 199.5 K to 191.7 K, 179.1 K to 172.8 K. The
  corpus: `jit` 161.3, 169.7, 248.8 to 157.6, 168.2, 235.2; `loose`
  117.0, 108.0, 132.9 to 113.4, 105.7, 128.0; but `coarse` 126.7,
  112.9, 151.9 to 123.7, 110.5, 162.9: One Must Fall's 120 M to 180 M
  (its intro, copies to video memory) 132 to 252.
- What that was. `Movs<16>`'s kernel was never asked there (4,000
  times before, for 5,000 to 8,000 words each), with the kernel
  there, the dry code not failing, the same steps compiled and the
  same entries. A repeat goes round within its step (`repeat_head`,
  `repeat_tail`), counting its elements, and asks its kernel at the
  sixth. A run is built twice: the first build says which fields are
  the same known constant at the loop's head and where it goes round,
  the second keeps them known at the head and makes the loop only if
  they hold at its end. Here the second build did not know twelve of
  them there (CS as cached: the element's way went through a call
  that forgets, which in the first build it had not: a trial of
  inlining `movs` kept in one build and over its budget in the
  other), so no loop was made: the run itself went round for each
  element, the count began again each time, and every element was a
  call of the interpreter's `movs` (under `coarse`, where `movs` with
  its limit checks does not fit a trial). Nothing fails; it is slow.
  `coarse`'s One Must Fall had gone 159, 168, 157, 152, 163 through
  the entries before: this, in and out.
- Change (`machine-jit`, `Em::repeat_tail`): a constant the plan keeps
  that the second build does not know at the loop's end is read (the
  value it has, or the field loaded), compared, and the loop goes
  round while it is so (known again there); one known to be another,
  or in pieces: no loop, as before. `MACHINE_JIT_STATS` says a loop
  not made, and the field.
- Measured, both: One Must Fall `coarse` 120 M to 180 M: 127. To
  600 M: One Must Fall `coarse` 67.30 G, `loose` 60.83 G; Jetpack
  70.13 G, 64.08 G; Lemmings 59.87 G, 57.07 G. The corpus: `jit`
  157.6, 168.2, 235.2; `coarse` 123.5, 110.5, 147.3; `loose` 113.4,
  105.7, 128.0.
- Exactness: the description's change is the machine's (the same
  answer, one half not asked). The loop asks more than it assumed.
  The six profiles keep their contracts in every stretch; the
  emitter's tests and the round pass.
- Outcome: kept (1a43272). One Must Fall since 2026-11-23, the corpus:
  `coarse` 159.3 to 147.3, `loose` 139.1 to 128.0, `jit` 248.8 to
  235.2.

### 2026-11-25: Jetpack's devices; a unit's table; the OPL heard or not

- Measured (`perf record`, `loose`, a run to 600 M less one to 300 M,
  by symbol; host instructions a guest instruction): Jetpack 110.2:
  compiled runs 48.4; `main` (the dispatcher, the replay loop and the
  interpreter in line) 17.2; the OPL 10.8 (`catch_up_opl` with its
  sample loop 5.7, `unit_OplExp` 2.1, `fn_op_clock` 1.6,
  `unit_OplLogSin` 1.5); the VGA's status port some 10
  (`jit_sp_io_read8` 4.1, `fn_advance` 2.3, `fn_read_io` 2.2,
  `catch_up_vga` 1.6); `catch_up_pit` 4.4; `board_sync_due` 2.5;
  `Segment`'s `eq` 2.1 (the dispatcher's keys).
- The tables: `OplExp` and `OplLogSin` are each a `let t: [u16; 256] =
  [...]` and an index; the Rust had the array a local, built at each
  call. Change (`gen.rs`): a local not assigned, given an array of 16
  or more integer constants, is `&'static` to the array. Jetpack to
  600 M (`loose`): 64.08 G to 63.20 G; Lemmings and One Must Fall the
  same; the saved states the same.
- `listen` (`targets/pc/opl.machine`): the host's, as the VGA's
  `draw_every`: off, a tick makes no samples (`played` counts them
  still; the timers and the status as they were; the voices stand).
  On unless the host says: the profiles and the benchmarks as they
  were. `at386_wasm.rs` exports it (`at_listen`); the page, which
  plays no sound, turns it off. By the page's emulator under Node,
  Jetpack, 120 s emulated from power-on, one run each: 8.9 s to 8.7 s
  (the boot and the titles are most of it; in play the OPL is a
  tenth).
- Exactness: the tables' values are the same. `listen` is a state
  more: the corpus's states recorded again; the six profiles keep
  their contracts; the round passes.
- Outcome: kept (b24255e). Left: the PIT caught up some 100,000 times an
  emulated second under `devices: lazy(10 us)` whatever it has to do;
  the status port's read.

### 2026-11-26: the games wait on the status port; skipping the wait, a first form

- Measured (a copy of the generated `loose` crate counting the port
  shims' calls by port; a run to 600 M less one to 300 M): Jetpack
  14.9 M reads of 3DAh, 5.4 M of 40h and 2.7 M writes of 43h;
  Lemmings 16.9 M reads of 3DAh and nothing else to speak of; One
  Must Fall under 1 M in all. Every compiled run that reads a port
  and goes round on it is `in al,dx`, a `test` of AL (with a constant,
  or with a register), a `jcc` back: one in Lemmings, seven in
  Jetpack. Three instructions a round: a sixth of each game's guest
  instructions.
- A status read is some 180 host instructions (by symbol, over the
  reads): the route from the code through the processor's bus and the
  AT bus to the port 54, the VGA caught up 32, the beam moved 46, the
  status 45. The status is cached by its stretch of the line and the
  beam has its way within a line: no one thing to take out; a route
  past the buses is not the model's.
- Tried, the wait skipped. `steady(mask, n)` (or `steady(mask, n,
  clock)`), a builtin in a component's model: while it answers a read,
  the bits `mask` of what it returns hold for `n` more ticks. The VGA
  says it of Input Status 1: the display bit to the end of the
  status' stretch, the retrace bit to the line vertical retrace starts
  or ends on, the rest always. `machine_runtime::steady` keeps one
  read's sayings (the port shims clear it; asking takes it). A run of
  4 steps or fewer with one step that reaches a bus calls
  `jit_wait_c` where it goes round (under `repeat: bulk`): if the
  round left the machine as the one before did, and the read's bits
  (all eight, in this form) hold, the rounds that fit before then, the
  devices' deadline and the steps allowed are counted as made, each
  taking what this round took.
- Measured (`loose`, 600 M from power-on; 57.07 G, 63.20 G, 60.83 G
  without; Lemmings, Jetpack, One Must Fall):
  1. The registers compared whole (`Regs`' `eq`): 62.79 G, 67.53 G,
     61.07 G. It skips: Lemmings, of 8.5 M rounds asked, 3.4 M skips of
     19.5 M rounds (5.7 a skip: the display bit changes twice a line),
     2.9 M not as the round before, 1.9 M whose hold was past (the VGA
     up to 10 us behind under `devices: lazy`); Jetpack 1.3 M skips of
     6.9 M rounds. But `Regs` holds the TLB and the like: 3.35 G in
     the comparison, 0.8 G copying it, and the hint's time by 128-bit
     division 2 G more in the status read.
  2. The round's writes compared (`Em::owed_into`: what the code owes
     where it goes round, stored in a few words): a round owes 26 to
     37 fields (the decode state each step sets, the registers, the
     pc), more than the 12 and then 24 words allowed: no run asks, the
     time at the end is the baseline's. The hint alone, said at every
     read: 63.31 G and 67.34 G; with its record a cell a saying:
     61.22 G and 66.10 G (some 150 host instructions a read).
- What it says: the mechanism is sound and finds the rounds (70% by
  the whole byte), but as built it costs more than it saves, three
  ways: (a) the hint must not be worked out at every read: only when
  a wait asks (the builtin's arguments evaluated on demand); (b) the
  round's writes are some 40 words, most of them constants of the
  steps: to be compared as such, not stored each round; (c) by the
  whole byte a skip is 5 or 6 rounds: the gain is in the mask (a wait
  for vertical retrace skipped a frame at once), which needs the
  emitter to know that the read's value reaches the branch only
  through `value & mask` and that what else the round writes is
  written before it is read (AL): liveness by bits, at the loop's
  head.
- Outcome: not kept (`experiments/2026-11-26-wait-loops-skipped.patch`,
  the whole of it as it stood). A project of its own: the mask and
  the on-demand hint together, or not at all.

### 2026-11-25: wait loops skipped by the bits they test

- Why and how: `research/wait-loops/README.md` (the design, and what
  came of it). In short: Lemmings and Jetpack spend a sixth of their
  instructions in `in al,dx; test; jcc` on the VGA's Input Status 1; a
  first form by the whole byte cost more than it saved (the entry
  before).
- Change. `machine-jit` (`Em`): for a run of eight steps or fewer,
  which bits of a bus read's value can change each value made from it
  (through `and` with a constant or a register, casts, locals,
  branches), and which of the machine's bits the round reads before
  it writes; `wait_found` where the run goes round: one read, no other
  call or access, the condition and what is written and read back by
  some bits `M` of the value, the rest constants. `steady(mask, n)`
  (sema, the generator: said by the component's context when asked,
  left out of a build that does not concede `waits`),
  `machine_runtime::steady`, the VGA's three sayings of Input Status
  1. `jit_wait_c`, called where a wait goes round (nothing stored for
  it): two rounds of equal time, the hint asked and taken, the rounds
  that fit counted. `concede: waits` in `loose`. SPEC 8.3c and 12.
- On the way: the analysis followed for every run made a build 8.5 ms
  for 3.5 (One Must Fall 60.83 G to 68.4 G with nothing skipped): now
  only short runs, only where `waits` is conceded. With `repeat: bulk`
  in place of a name of its own, Jetpack's `blocks` did not keep
  `jit`'s picture (4 rows for 2, one stretch) or FM (3 of 1,779), nor
  `coarse` `lazy`'s FM: the rounds do not all take the measured time.
  A local's note kept by the value read back differed by backend, and
  the corpus under Node in 9 stretches of 36: now by the local.
  rustc crashed (SIGSEGV) three times building generated crates under
  the 8 GB address-space cap: builds now run under 12 GB
  (`corpus_bench.py`, the round's script).
- Measured (`perf stat`, `loose`, 600 M from power-on): Lemmings
  57.08 G to 51.27 G (10.2%), Jetpack 63.28 G to 59.51 G (6.0%), One
  Must Fall 60.83 G to 61.38 G (0.9% dearer: no such loops, and its
  short runs are followed). The corpus (Jetpack, Lemmings, One Must
  Fall): `loose` 113.4, 105.7, 128.0 to 108.6, 97.6, 129.7; `coarse`
  123.5, 110.5, 147.3 and 122.9, 110.6, 147.5; `jit` 157.6, 168.2,
  235.2 and 157.1, 168.3, 235.3. The waits found: Lemmings' one loop,
  bits 08h; Jetpack's, 08h and, where the test is with a register,
  the register's bits.
- Exactness: what the machine does is unchanged, the steps made count
  the rounds; the time is a concession (`waits`). The six profiles
  keep their contracts in every stretch; `loose` of `trusting`:
  Lemmings all equal, Jetpack 5 frames of 419 (the worst 262 cells)
  and 3 FM samples of 1,777, One Must Fall 2 frames of 371 (17
  cells): within what it claimed before. The corpus under Node, 36
  stretches of 36 as natively. The emitter's and runtime's tests and
  the round pass.
- Outcome: kept (983ab67).

### 2026-11-26: what a wait's writes are made from; waits on memory

- Why: the next step of `research/wait-loops`: a loop that polls
  memory an interrupt's handler sets needs no device's hint. And, seen
  on the way, the rule kept the day before was not sound: a field the
  round reads first and writes from the value read had its bits put
  in the mask and was let through, though it may be written from its
  own old value too (`in al, dx; add bl, al; test al, 8; jz`: BL is
  another each round).
- Change (`machine-jit`, `Em`): each value carries which of the
  fields read before they were written it was made from (by number,
  through every operation, local and branch); where the run goes
  round, a field read first and written is let through only if it is
  made of none the round writes. A read of direct memory where the
  code is not rare no longer rules a run out; a run that reaches no
  bus on the way round is a wait with no bits. The shims note a bus
  reached (`jit_wait_far`); `jit_wait_c`, given no bits, asks no
  device and counts rounds to the devices' deadline, if no bus was
  reached since it was last asked. SPEC 12.
- Measured (`loose`, 600 M from power-on): Lemmings 51.27 G to
  51.41 G, Jetpack 59.51 G to 59.56 G, One Must Fall 61.38 G to
  61.42 G; the time at the end the same in all three. The corpus:
  `loose` 108.6, 97.6, 129.7 to 108.7, 97.8, 129.9; `jit` and `coarse`
  as they were. The waits on a device found as before (in a run's
  first build some are refused for a flag the step writes from itself,
  which the second build knows as a constant). Waits on memory: one,
  six steps of One Must Fall with no read of memory at all; the short
  loops of these games write memory, repeat a string instruction, or
  count a register down (refused, rightly).
- Exactness: stricter for the waits on a device; the six profiles keep
  their contracts in every stretch (`loose` of `trusting` as the day
  before); the corpus under Node 36 of 36; the round passes.
- Outcome: kept (f891cc4): the rule because it is needed, the waits on
  memory because they cost nothing and are right, though these games
  have none to speak of.

### 2026-11-26: One Must Fall in a fight; the 386 overclocked

- Why: in the page the game's fights were said to be nearly
  unplayable at its fastest setting. Every figure for the game so far
  was of its introduction and menus.
- Measured (Node, `loose`, the page's `emu.js` by `smoke.mjs` with
  keys pressed through the menus, the pictures looked at): in a fight
  30 emulated seconds take 5.2 s, 5.8 times real time. The host is
  not what is slow: the machine is a 386DX at 25 MHz, some 4.7 M
  instructions an emulated second, and the game wants a 486.
- The same machine with the processor's clock 66 and 100 MHz (the
  bus's divider 8 and 12, its clock as it was; nothing else changed):
  both boot and play; the menu is reached sooner and a round is over
  sooner. Guest instructions an emulated second, to the menu: 4.6 M,
  8.8 M, 11.9 M. In a fight: 3.6 and 3.0 times real time.
- Outcome: `bench/wasm/build.sh PROFILE MHZ` makes such a module
  (`at386-PROFILE-MHZ`), and the page has a choice of the clock. No
  machine there was; a 486 is the one to describe
  (`research/i486`).

### 2026-11-27: a 486 AT

- Why: One Must Fall wants a 486, and the overclocked 386 gets a
  third less of its clock than it is given (bus time does not shrink).
- What (`research/i486`): `isa I486: I386` with the 486's
  instructions and state; `targets/i486/timing.machine`, Intel's
  published counts (not measured: no traces of a 486 were found);
  `At486Vga`, the 386 AT's devices with a 66 MHz core and a 33 MHz
  local bus, system memory reached through a bus whose transfers take
  no clocks (a cache that always hits).
- Measured (Node, `loose`, `smoke.mjs`, the same keys into a fight,
  the pictures looked at; 30 emulated seconds of the fight): 27.6 M
  guest instructions an emulated second, at 4.2 times real time.
  The 386 at 25 MHz: 4.9 M at 5.8 times; at 100 MHz: 15.8 M at 3.0
  times. From power-on to 600 M instructions the machine makes only
  an instruction in 11.5 clocks: the BIOS runs from ROM on the bus,
  and waits.
- The host does more guest work a second on the 486 (116 M
  instructions against 47 M on the 386 at 100 MHz): system memory
  costs it no bus time to keep. The estimate made beforehand (1.8 to
  2.1 times real time) was too low for that reason.
- The 386 is as it was: its vectors (29 fail, as before), its timing
  comparison (44.2% exact, 77.0% within a clock), the six profiles'
  contracts on three games, the round.
- Outcome: kept (23e69f9). No claims between the 486 AT's profiles yet:
  it has no corpus.

### 2026-11-27: registers speculated on only if widely read

- Why: One Must Fall on the 486DX was choppy in the page, below real
  time. The dispatcher's counts (native `loose`, the corpus's keys):
  of 60 M steps in the fight 17 M compiled and 38 M replayed, 200
  compiles and 200 guards given up, every 60 M steps without end.
  `jit_spec_places` listed twelve registers: the 386's four and FCW,
  FSW, FEMPTY, FIP, FCS, FOP, FDP, FDS. The rule (read by a fn, written
  by at most three instructions themselves) took them: the x87 here is
  one escape instruction whose fns write them. The status word changes
  with nearly every floating-point instruction, so a run compiled for
  its value was refused at entry, and compiled again after eight
  refusals; each write ended the run besides.
- What (`gen/trace.rs`, `jit_spec_regs`): a register is speculated on
  only if the istream's hooks read it, or an eighth of the
  instructions do, themselves or through the fns they call. On the
  486DX: CS_REAL, CR0, CR2, CR3 again.
- Tried first and wrong: counting the instructions that write a
  register through fns (the x87 is one instruction; CR2 and the TLB are
  written through the fault path by 130).
- Measured (`at386_run` with `AT386_KEYS`, the corpus's nine key
  presses; perf instructions:u, to 1,500 M guest instructions less to
  1,200 M: the fight): 120.2 G host instructions before, 40.0 G after
  (401 to 133 a guest instruction). From power-on to 1,500 M: 339.7 G
  to 192.6 G. Guards given up in the window: about 1,200 to 0; steps
  compiled 115 M of 300 M to 250 M of 300 M. The page's worker under Node, the
  same two minutes: 0.4 to 0.9 of real time before, 1.00 after; sound
  or a picture over 100 ms late 210 times before, 10 after.
- Lowering the compile threshold instead made it worse (16,384
  entries: 12.8 s for the window; 256: 79.9 s): more of the same
  compiles.
- Exactness: the 386's `loose` and the Z80's `jit` generated code are
  the same byte for byte. The 486's contracts are to be run again.
- Still seen in the window: 64,000 runs recorded over themselves and
  28,000 over another (the table of 16,384), 44 M steps replayed.
- Outcome: kept (4f41145).

### 2026-11-27: the page's stops; a run's locals shared

- Why: One Must Fall's sound in the page was choppy and the game at
  times sluggish, the machine at full speed on average.
- Measured in the page itself (headless Chromium 159 driven over its
  debugging port, the page saying each second its speed, its longest
  turn, the sound in hand and how long none came out; One Must Fall,
  486DX, `loose`, Enter every six seconds, the second 45 s of 90):
  12 to 17 seconds under 0.97 of real time, 1.7 to 2.4 s of silence,
  turns of 100 to 420 ms. Figures move by half between two runs.
- What the stops were: not the modules' making in the browser (0.5 ms
  each, lazily) nor our compile by the profile (2% of the worker's
  time), but the engine compiling a module's function when first
  called, which a profile gives to the caller (`jit_burst`). The 365
  modules compiled eagerly under Node 22 (`--no-wasm-lazy-compilation`):
  2,459 ms, a median of 1.0 ms, the worst 199 ms; 0.05 ms a KB for the
  small and 0.42 for the big. The writer gave every value a local: a
  median of 1,835, at most 18,535, and the quick compiler keeps a state
  of each at every join.
- What (`machine-jit/src/wasm.rs`, `Writer::assign`): a value read
  only in its block takes a local from a pool and gives it back after
  its last read; one other blocks read, after the last of them as
  written, or after the outermost loop that holds one of them and not
  its own block (the function is written once to learn the order and
  the loops, then again). A block's parameter and a variable keep
  their own. Written by label (no shape), only the first.
- Measured: within blocks alone 891 ms, the worst 56 ms (median 471
  locals, at most 7,171); with the other blocks 713 ms, the worst
  45 ms (at most 6,224: the rest are parameters and variables). The
  module's saved state at 700 M instructions is the native program's.
  In the page: 1 to 2 seconds under 0.97, 0.1 to 0.4 s of silence,
  each second's longest turn a median of 24 ms, 70 ms at nine in ten,
  the worst 110 to 200 ms.
- The page besides: a turn makes up what a stop missed (to a quarter
  of a second), the player's speed follows what is in hand evened over
  a second and by half a percent at most (it followed it from moment
  to moment by 2%: the pitch wavered), and it keeps 80 to 160 ms in
  hand, passing over what a stop leaves beyond that.
- Not kept: compiles kept so many guest steps apart (20,000 to
  1,000,000: within the noise); a lower threshold (4,096, 1,024, 256:
  silence 1.2, 3.0, 2.9 s; the turns are our compiles now); runs capped
  at 24 steps (`MACHINE_GEN_STEPS`: the engine's worst compile 18 ms,
  at most 2,895 locals, but the fight 40.0 G to 41.4 G host
  instructions and the page's turns no shorter).
- Left: turns of 70 ms and more are our own compile of a long run in
  WebAssembly (natively 50 ms for 64 steps): only a cheaper compile, or
  one made off the machine's thread, takes them away.
- Outcome: the locals kept (779865d).

### 2026-11-27: the VGA's picture made by the graphics processor

- Why: the first use of a kernel (SPEC 12.4), and the VGA is where a
  picture costs the machine most: its line drawing and the worker's
  conversion of each frame were some 17% of One Must Fall's time in the
  page under `loose` (the profile of 2026-11-27).
- What: the display as a function of a dot (`Vga.dot_colour`; since
  2026-11-28 the element of `kernel scanline`);
  `machine shader --kernel` writes it as WGSL (`gen/shader.rs`); the
  module hands over what it reads at each frame's end (`at_kernel_take`:
  42 words of state, the planes, the DAC's colours); the page's `gpu.js`
  runs it as a fragment shader over a WebGPU canvas. With it on the
  machine draws none of its lines (`draw_every` 0) and the worker
  converts and copies no frame.
- Exactness: the shader's frame is the Rust's in every dot of four
  screens (`bench/shader/vga.sh`, as a compute shader;
  `vga_present.mjs`, as the page's presenter into a texture). It is not
  the frame the machine draws where the picture moves: made at the
  frame's end from the memory of that moment (1,224 dots of One Must
  Fall's menu, none in the other three screens: a first count, of 272
  to 1,386 in three, took in dots past the width shown). Nothing the machine does depends on
  it: drawing is output alone.
- Measured, the share of the worker's time spent in its turns (the
  page's status line), One Must Fall:
  - `reference`, 386, the user's browser and graphics processor: 68 to
    72% with the machine drawing, 58 to 61% with the kernel; 0.23 ms a
    frame to hand the buffers over; the picture the same to the eye.
  - `loose`, 486DX2, headless Chromium (a software adapter, which
    shows no canvas: the worker's side alone), Enter every six seconds,
    the second 35 s of 70, twice each: 42% and 40% with the machine
    drawing, 25% and 28% with the kernel.
  - `loose`, 486DX2, the user's browser and graphics processor: 41 to
    55% with the machine drawing, 23 to 38% with the kernel, with
    spikes in both (the translator's compiles).
  Not host instructions: the page's own measure, of a browser's worker.
- 2026-11-28: the page's lines made from a log of the kernel's
  invocations (each line with the memory of its moment; the picture
  the machine's own drawing in every dot of four screens), in place of
  the frame's end. The log costs the worker something: `reference` 386,
  Lemmings' title, headless: 35% with the machine drawing, 28% with the
  log (24% when the kernel was made once at the frame's end).
- Not measured: the graphics processor's own time a frame.
- Outcome: kept (ef98440), behind the page's checkbox, off by default.

## Open leads

- **The steps not compiled** (2026-11-16, runs chained by a shim):
  2 to 3% of the steps in the games' windows are replayed, not
  compiled, and cost with the interpreter's fns a sixth of Jetpack's
  host instructions: which runs they are (entered too seldom, or
  recorded again), and what a replayed step costs (its prologue and
  tail, the devices asked a step).
- **Video memory from compiled code** (Lemmings: 35 of 107): the VGA's
  byte write and read behind a shim each; a write mode and a plane mask
  speculated on, as a segment is.

- **What a compile costs** (2026-11-14 on; 2026-11-15, where the
  host's instructions go): 9 ms a run under `lazy` (it was 16). One
  Must Fall is two thirds compiling and steps not compiled in its
  intro, a third in its menu, its profile flat: only a compile several
  times cheaper helps it, no threshold does. In the compile: the
  register allocator (a third of it; the single-pass one makes code
  that costs more than it saves), the emitter's states cloned at every
  branch and its joins (`enter_pads`: owed fields sought in vectors),
  `sink`'s passes. And a step not compiled costs 480 host instructions:
  the replay loop's prologue and tail a step (the latches, the time in
  128 bits, the devices asked) are a third of that.
- **Devices** (2026-11-15: a quarter of Lemmings and of Jetpack warm):
  the VGA's write path and its catch-up; the FM chip's and the timer's
  catch-up in Jetpack.
- **DOSBox's ways as knobs** (asked 2026-11-15; 36 host instructions a
  guest instruction on One Must Fall where our compiled code was 73):
  `timing: nominal(n)` (every instruction the same time: no timing
  entry, no fetch charge; time goes free); the segment check folded by
  speculating on the segment (exact); memory through a table of host
  pointers a page, A20 as a remap (exact); runs chained in compiled
  code (exact); `idle: skip`.
- **A JIT for WebAssembly**: a second backend of the emitter writing
  wasm modules at run time (as v86 does), the browser compiling them;
  runs in batches a module, compiled in a worker; time in 64-bit
  cycles (no i128); the passes over Cranelift's IR need their like.
- **One Must Fall's intro** (1.5 G an emulated second, 400 host
  instructions a guest instruction: twice its menu).

- **Drawing's stores:** one bounds-checked word a dot now (2026-11-12);
  the generator proving the frame's indices in range would drop the
  check.

- **Runs that follow each other compiled into one function**: superblocks
  from the last link did not pay (above); a trace tree grown from the
  exits actually taken, with the key compared by value at its seams (for
  Jetpack's far calls), is what is left of the idea.
- **Lazy device catch-up:** skip a device's catch-up before a transaction
  whose handler reads none of what its tick writes, while the tick reports
  nothing due before then (the VGA's memory accesses, the PIT's reads).
  Lemmings' VGA catch-up is 23% of its window, undrawn.
- **A shorter path to video memory** in the emulator profiles: the
  bridge is flattened (above); the board's context and the processor
  model's layers are left (about 5% of Lemmings, by the sizing).
- **Compiled 32-bit code** (One Must Fall's compiled code, 73 host
  instructions a guest instruction against DOSBox's 36 for all of it).
- **Rare paths out of line** (README 2026-11-08: 18 a step, 47 IR
  instructions each).
- **The interpreter's A20 cost** (+3.6% on chk): record a run's gated
  address with it, keeping `trace` and `decode` timing fetches alike.
