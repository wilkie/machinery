# The N64: one description for the exact machine and the fast one

Asked 2026-11-27: how the language would describe the N64's hardware
and the libraries its games use, so that what comes out is a mix of
machine emulation and shader code that plays a typical game; and
whether the first of it can be built now. This note is the design and
its order of work. The language's part is in `SPEC.md` 7.1 (built) and
12.4 (proposed); `research/later-consoles` is the earlier verdict,
which this takes further.

## Why the machine suits the project

Every N64 emulator chooses. Either it runs the graphics processor's
microcode and makes the rasteriser's pixels as the hardware does (slow,
and right), or it recognises what the microcode is for and hands
triangles to the host's graphics card (fast, sharper than the console,
and wrong in ways nobody measures). The two are separate programs
written by separate people, and what the fast one gives up is known by
reputation.

The project's premise is that both come from one description, and
that what the fast one concedes is stated and checked against the
exact one on recorded play. Here that means: high-level emulation
whose claims are verified against low-level emulation. Nothing does
that today.

## The machine in the language's terms

| Hardware | What it is here |
|---|---|
| VR4300 | An isa: 64-bit MIPS III, a TLB, an FPU (IEEE single and double: units, as the x87's are), big-endian. |
| RSP | A second isa: a MIPS subset with a vector unit of eight 16-bit lanes, running microcode the game loads into its 4 KB. |
| RDP | A component driven by a list of commands. Per primitive it walks edges; per pixel it fetches and filters texels, combines, blends, tests depth, counts coverage. The per-pixel work is units; the walk is a kernel (12.4). |
| VI | Scan-out, with filters of its own (anti-aliasing from coverage, a divot filter, dither, gamma): units over the frame. |
| AI, PI, SI, the cartridge and its lock-out chip | Ordinary devices on a bus. |
| RDRAM | A `mem` the processors and the rasteriser share. The framebuffer is a range of it that programs read back. |

"The libraries" are the microcode: a handful of graphics ones (Fast3D
and its descendants) and audio ones, shipped in every cartridge from
Nintendo's kit, with a few studios writing their own.

## What comes out of one description

- **The reference.** Both processors interpreted; the RDP's kernel a
  loop over pixels calling its units. Exact where the hardware is
  known, slow.
- **An exact emulator.** Both processors through the translator; the
  kernel handed to the host as a compute shader made of the same units
  (SPEC 7.1), the framebuffer kept on the host while only the
  rasteriser touches it. The pixels are the reference's: that is a
  claim (`picture: equal`), checked on a corpus.
- **A fast emulator.** Recognised microcode replaced by model code
  that walks the display list directly (`substitute`, 12.4), which owes
  the same commands to the rasteriser; and, a step further, the
  rasteriser's commands drawn by the host's own triangle rasteriser at
  whatever resolution. The first claim is `equal` and can hold. The
  second is not the hardware's picture, says so, and is measured.

## What had to be shown first, and is

That a unit can be shader code and Rust and be the same function. It
is the piece everything above stands on, and it did not exist.

- `machine shader` writes units as WGSL (SPEC 7.1;
  `machine-model/src/gen/shader.rs`).
- `bench/shader/check.sh` makes a unit both ways over the same
  arguments and compares every word: the Rust in a generated crate,
  the WGSL in a headless Chromium's WebGPU on its software adapter.
- `targets/n64/rdp.machine` has the first of the rasteriser as units:
  the colour combiner with its nine-bit inputs and clamp, the blender
  with its divide forced off, a pixel made of them in four settings.

Measured 2026-11-27, 4,099 calls each (the corners, then 4,096 at
random), every word the same:

| Units | From |
|---|---|
| `RdpCombine`, `RdpClamp`, `RdpBlend`, `RdpPack`, `RdpUnpack`, `RdpPixel` | `targets/n64/rdp.machine` |
| `Alu<8>`, `Alu<16>`, `AluFlags<8>`, `AluFlags<16>` | the 286's ALU: enums, bundles, tuples, `match` |
| `ApuPulseOut`, `ApuTndOut`, `ApuNoisePeriod`, `ApuDmcRate` | the NES's sound chip: tables of constants |
| `SbArgs`, `Mc6845Timing`, `Mc6845Address`, `Mc6845Outputs`, `VgaCrtcRow`, `VgaCrtcAddress` | the PC's video timing: bundles and arrays as arguments |

`Alu<32>` is refused (a 33-bit sum), as it should be. A shader with a
rounding constant changed by one is caught, though by 6 calls of
4,099: random arguments are a coarse net, and a unit's own `test`
blocks remain the place for its particular cases.

What this does not show: that these units are the N64's arithmetic.
They are written from memory of the software references and have been
compared with nothing but each other's two renderings. That comes at
stage 4, against a software rasteriser, frame for frame.

## The VGA's display as a kernel (stage 2, 2026-11-27 and 28)

`kernel scanline(line)` in `targets/pc/vga.machine` (SPEC 12.4): each
dot of a line the DAC's colour for what `dot_index` finds under the
beam, reading 42 words of state and two memories, which it says and the
checker holds it to. `machine shader --kernel Vga.scanline` writes its
element and all that calls (four model fns, four units) as 214 lines of
WGSL; `bench/shader/vga.sh` runs the PC to four screens.

| Screen | The kernel's lines at each line's time, against the machine's drawing | The shader against the Rust, one frame | That frame (made at the frame's end) against the machine's |
|---|---|---|---|
| 80-column text (boot) | every dot the same | every dot the same | the same |
| Lemmings, 16 colours in planes | every dot the same | every dot the same | the same |
| Jetpack, 256 colours | every dot the same | every dot the same | the same |
| One Must Fall's menu, 256 colours | every dot the same | every dot the same | 1,224 dots differ |

The first column is new with the item: the model's own line drawing
(`render`, written for speed) and the kernel (written as a function of
a dot) are two descriptions of one picture, and now they are run side
by side and compared. The last is why a host cannot make a frame's
kernel at the frame's end: One Must Fall's menu was changing as the
beam went down it.

(An earlier reading of this, on 2026-11-27, counted 272 to 1,386 dots
in three screens. Most were not the picture's: dots past the width
shown, where the machine's frame still held what a wider mode had left.
Compared over the dots shown, only One Must Fall's differ.)

In the page (`bench/wasm/page/gpu.js`, a checkbox): the module hands
over what the kernel reads at each frame's end and the kernel runs as a
fragment shader over a canvas; the machine draws no lines and the
worker converts no frame. Measured as the worker's share of time on One
Must Fall: 68 to 72% down to 58 to 61% on the `reference` 386, and 41
to 55% down to 23 to 38% on the `loose` 486, both in a browser with a
graphics processor (0.23 ms a frame to hand over, the picture the same
to the eye). The graphics processor's own time a frame is not measured.

## What is uncertain

- **Timing.** There are no captured cycle traces for this machine and
  its games do not depend on the cycle. The reference would be exact in
  instructions, registers, the order of events and pixels, and
  "plausible" in time. That is a weaker claim than the 386's or the
  6502's, and the description should say where it is made.
- **Material to test against.** Good test cartridges exist for the
  processor and the rasteriser, and a software rasteriser whose frames
  can be compared; nothing like the hardware vectors the 6502 had.
- **Speed.** The earlier note stands: 60 to 90 M instructions a second
  wants compiled code several times cheaper than the 386's is here. An
  exact rasteriser in WebGPU compute is known to be possible natively;
  nothing here has measured it in a browser.
- **WGSL's 32 bits.** Some of the rasteriser's arithmetic (edge
  coefficients, texture coordinates with perspective) is wider. Those
  units must be written within 32 bits or split in two words, by hand
  or by the lowering. Not yet met.
- **Ordered writes on a graphics processor.** Keeping primitive order
  per pixel in a compute shader is the hard part of the exact
  rasterisers that exist. The kernel's `ordered` names the need; how
  the backend meets it is unwritten.

## Order of work

1. **Units as shader code, checked.** Done (this note).
2. **A kernel over a frame, on something that exists.** The VGA
   (below): the `kernel` item with what it reads and writes said and
   checked; its lines, at each line's time, the machine's own drawing;
   its element as a shader, the frames the same; and made by the
   page's graphics processor a line at a time from a log of its
   invocations, each line with the memory of its moment, the picture
   the machine's own in every dot. Still to do: the choice as a
   profile's (`kernels: host`), the memory written kept on the host,
   and `ordered`.
3. **The VR4300 with RDRAM and the simple interfaces.** Begun
   (`targets/n64/vr4300.machine`): the MIPS III integer instructions,
   branches with their delay slots, loads and stores, HI and LO, an
   exception and its return; 110 instructions, 24 tests of its own.
   The board, its first (`targets/n64/n64.machine`): RDRAM, the
   cartridge and the peripheral interface with its copy to memory, and
   places kept as written for every other interface. Checked
   2026-11-28 against Dillon's N64 tests (26 ROMs, each one
   instruction over some 100,000 cases, fetched from the cartridge by
   the interface's copy, its verdict in r30; `targets/n64/
   n64_test.rs`): all 26 pass on the board, 55 M instructions in 2.1 s
   natively under `reference`. A first timing table says a cycle an
   instruction, so that time moves. Then the video interface's
   registers and beam, and krom's CPU tests (`research/n64/krom.py`
   fetches each test's program without the cartridge's first 4 KB,
   where the console's boot code is, and the picture it is to show):
   each an instruction over some cases, with what it got and PASS or
   FAIL written on a 640 by 480 screen. The harness reads the picture
   from memory where the video interface says, looks for those words
   in the tests' own fonts, and compares the picture with the
   collection's (a frame of 240 lines is shown there with each line
   twice). All of the collection's processor tests that have a
   picture beside them: 94 (the adds and subtracts at both widths,
   the logic, the multiplies and divides, the loads and stores, LL
   and SC, every shift; of the floating-point unit its arithmetic,
   square root, conversions, roundings, every comparison, and its
   registers in both of Status's modes; Cause, with the timer's
   interrupt; the cartridge's copies to memory from addresses and of
   lengths that are not whole words). 1,515 PASS and no FAIL; 91
   pictures the collection's in every dot, two of its pictures of
   earlier builds laid out otherwise, and one test left out: it copies
   from the cartridge's boot code, which is Nintendo's and not among
   the files here.

   What those found: the cartridge interface's copy was a plain one,
   and is now the hardware's (blocks that end on memory's multiples of
   eight and its rows, whole words from the cartridge, the registers
   read back as the copy leaves them); and three values the boot code
   leaves, which the harness, standing in for it, now sets (Status
   with the floating-point unit usable, Cause, LLAddr).

   Still on the isa's own tests alone: the TLB and its exceptions, and
   interrupts other than the timer's. The floating-point unit is on
   IEEE units (`targets/fp/ieee.machine`, checked against a host's
   arithmetic in every rounding mode, some 35,000 cases) with the
   VR4300's own rules around them (what it calls unimplemented, its
   NaNs); those rules are from memory of the emulators that pass the
   hardware's tests, and the collection's tests do not reach them.

   The serial interface, and the boot chip behind it as a running
   program meets it: its 64 bytes of RAM, the copies to and from
   memory, and the controllers' protocol for four controllers without
   accessories (`N64Si`; a host sets `buttons`, `sticks`, `plugged`).
   Checked by the collection's input test, which draws a dot the pad
   moves: at rest its picture is the collection's; the pad held right
   and then up, the dots run right and then up and nowhere else; the
   controller unplugged, nothing moves. Its test of the vertical
   interrupt counts seconds of sixty interrupts, and at eight and a
   half seconds shows the collection's 8. Two hello-worlds are the
   collection's pictures a line higher (their sources put the text
   where it is here); the test of memory's own registers is left out,
   those not being described.

   To come: the audio interface, the accessories and the cartridge's
   EEPROM, memory's registers.

   **The signal processor** is described (`rsp.machine`: the 32-bit
   integer core, the vector unit's 61 instructions with its
   accumulator, flags and divider, the vector loads and stores) and
   runs on the board (`N64Sp`: its two memories, its registers, its
   copies to and from memory, started and stopped by the main
   processor). It is the first second processor in a system: the
   component steps it (`step_processor`, SPEC 12.4). Of the
   collection's tests of it, the 56 that need no display processor:
   50 pass (the integer instructions; of the vector unit the
   multiplies and accumulations, the MPEG pair, adds, selects, clips,
   logic, reciprocals, the accumulator's read, LTV, LWV and the
   transposes, four of the reserved numbers; a sort; instruction
   memory; the copies' alignment and stride), 39 of their pictures
   the collection's in every dot and the other eleven the same text
   in a frame captured a line or two lower. Six are disputed and
   counted neither way: tests of reserved instruction numbers (`VACC`, `VSUC`,
   `VNULL`, `VEXT*`, `VSAC`) that expect an accumulator added to or
   cleared, where the description has what ares has (the sum of the
   operands left in the accumulator's low bits and a zero result, or
   nothing), ares being held to tests run on the console. Which is
   the hardware's is not settled here.

   **The display processor** is described (`N64Dp`, in `n64.machine`,
   on `rdp.machine`'s units): its registers and command list (from
   memory, or the signal processor's, whose coprocessor 0 reaches
   it); the edge walker with a dot's coverage; fill mode; copy mode
   (64 bits a step, by the byte); one- and two-cycle modes with the
   chip's pipeline showing where it does (the texel made a dot
   ahead, the second cycle a dot behind the first): shade and depth
   with their correction at a part-covered dot, the perspective
   divide, levels of detail with detail and sharpen, textures of
   every size and format with palettes, clamp, mask and mirror, the
   three-texel filter and the YUV convert, the three loads as 64-bit
   steps into texture memory's words, the combiner with its chroma
   key and constants, the alpha compare, the depth compare and its
   packed store, the blender with its divide and shifts, dither,
   coverage kept in the picture and in memory's ninth bits, and the
   conditions that stop the chip for good. It draws through the bus
   a byte at a time, in the reference: nothing of it is a kernel or
   a shader yet.

   **Held to an oracle.** The collection's pictures of it are an
   emulator's, not the console's (its filtered texels are half as
   bright as any weighing gives; a palette of intensity and alpha
   comes out a colour its data does not hold; some 32-bit tests'
   pictures are their 16-bit twins' files), so they are held to only
   as far as they can be: every dot, a step of colour, or shapes
   alone. What the description is held to instead is angrylion's
   rasteriser, which is the one checked against the console's
   output: `research/n64/oracle` builds it (fetched beside the test
   ROMs, never committed; MAME's old licence, no commercial use)
   into a program that is given each command list the board was
   given, with memory as the board had it, and compares memory
   after, byte for byte (`check.sh`). The description was written
   from memory of that rasteriser and then, the oracle disagreeing,
   corrected against its source read as a reference: none of its
   code is here.

   - All 131 of the collection's tests of the display processor
     leave memory as the oracle does in every byte (the 93 with
     plain names and the 38 of loads, masks, coordinates, alpha
     compare and coverage, the combiner's range, two cycles).
   - Lists made at random (`fuzz.sh`; the harness's `fuzz`: scissor,
     pictures of 8, 16 and 32 bits over one memory, every mode bit,
     tiles, loads, rectangles, triangles with every attribute) are
     held the same way, and there the oracle also checks the random
     state, what a dot leaves for the next, and texture memory. Of
     48 seeds, 33 agree through all their lists (10 or 20 each);
     the other 15 part at some list, most by a few bytes. Three
     were looked into: all in two-cycle mode, by memory's ninth bits
     (which the oracle keeps through rejected dots and byte writes
     in ways not yet described), by coverage times alpha across
     dots, and by a dot the oracle rejects. Not yet found out.

   Two things in the oracle were corrected, both in `research/n64/
   oracle` and said there: an 8-bit fill's byte, and the set-up of
   its first state. One combination is kept out of the random lists
   (a palette on a 4-bit YUV tile, unfiltered), where the oracle
   takes entry 0 for every texel by what reads as a slip.

   One test fails and is marked so in the harness (`RDPModeInput`):
   its menus are drawn and its lists leave memory as the oracle
   does, but the picture it shows behind them is not there. Not
   found out; it may not be the display processor's fault at all.

   What the oracle cannot say: whether angrylion is the console's
   in a corner no one compared (it is the best there is, not the
   chip); and noise, which here is the oracle's own generator so
   that the two can be compared at all.

   Not checked by any test: the vector unit's VCH, the square roots,
   most of the vector loads and stores (LPV, LUV, LHV, LFV, LRV and
   the stores of their kinds), which are from memory of ares.
4. **The RSP, exactly**; then **the RDP as units and a kernel in
   Rust**, compared frame for frame with a software rasteriser.
5. **The kernel on the host**, `picture: equal` on a corpus.
6. **`substitute`**: one graphics microcode replaced, its contract
   held on the corpus; then the looser picture, measured.

Two processors in a system is needed from stage 4, and is also what
the SNES was waiting for.
