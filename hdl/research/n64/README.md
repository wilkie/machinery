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

## The VGA's display as a kernel (stage 2, begun 2026-11-27)

`Vga.dot_colour(line, x)` in `targets/pc/vga.machine`: the colour of a
dot from the registers and the planes, which the model already had as
`dot_index` (what the DAC's comparator sees under the beam). `machine
shader --kernel Vga.dot_colour` writes it and all it calls (four model
fns, four units) as a compute shader of 214 lines that reads 42 words
of state and two memories; `bench/shader/vga.sh` runs the PC to four
screens and makes each frame by the Rust and by the shader.

| Screen | Size | Dots lit, colours | Shader against Rust | The machine's own frame |
|---|---|---|---|---|
| 80-column text (boot) | 720 by 400 | 10,420 in 3 | every dot the same | the same |
| Lemmings, 16 colours in planes | 720 by 350 | 90,657 in 15 | every dot the same | 801 dots differ |
| Jetpack, 256 colours | 720 by 400 | 248,676 in 124 | every dot the same | 272 dots differ |
| One Must Fall's menu, 256 colours | 720 by 400 | 197,756 in 135 | every dot the same | 1,386 dots differ |

The last column is the frame the machine drew a line at a time as the
beam went. It differs where the picture was moving: the kernel was made
for the whole frame at one moment. That is the design's hard part
showing itself early, and it is about reads, not only writes: a line's
kernel must be made with what it reads as it stood when the line was
shown.

In the page (`bench/wasm/page/gpu.js`, a checkbox): the module hands
over what the kernel reads at each frame's end and the kernel runs as a
fragment shader over a canvas; the machine draws no lines and the
worker converts no frame. Measured as the worker's share of time on One
Must Fall: 68 to 72% down to 58 to 61% on the `reference` 386 in a
browser with a graphics processor (0.23 ms a frame to hand over, the
picture the same to the eye); 40 to 42% down to 25 to 28% on the `loose`
486 headless. The graphics processor's own time a frame is not
measured.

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
2. **A kernel over a frame, on something that exists.** Begun, on the
   VGA (below): its display as a function of a dot, made by the Rust
   and by a compute shader, the frames the same. Still to do: the
   `kernel` item itself with its declared reads and writes, a line's
   kernel made with the memory of the line's time, and the frame kept
   on the host and shown from there.
3. **The VR4300 with RDRAM and the simple interfaces.** A 64-bit isa,
   the test cartridges that draw with the processor alone.
4. **The RSP, exactly**; then **the RDP as units and a kernel in
   Rust**, compared frame for frame with a software rasteriser.
5. **The kernel on the host**, `picture: equal` on a corpus.
6. **`substitute`**: one graphics microcode replaced, its contract
   held on the corpus; then the looser picture, measured.

Two processors in a system is needed from stage 4, and is also what
the SNES was waiting for.
