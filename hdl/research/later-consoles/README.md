# The SNES and the N64: what they would ask

Not a design: an assessment, to say where the trouble is before
anything is planned. From memory of public documentation; nothing was
measured.

## The SNES

More of what the NES asks, and one new thing.

- **Processor**: a 65C816, a 6502 grown to 16 bits with a 24-bit
  address: more modes, the same kind of description. Cycle vectors
  exist (SingleStepTests has a 65816 set). Its cycles are not all the
  same length: an access is 6, 8 or 12 master clocks by the address it
  goes to. That is a bus whose wait depends on the address, which the
  language has.
- **A second computer for sound**: an SPC700 processor (vectors exist)
  with its own 64 KB, its own 24.576 MHz crystal, three timers and a
  DSP that mixes eight voices of compressed samples with an echo
  filter, 32,000 samples a second. It talks to the main processor
  through four ports.
- **Video**: two chips, 341 by 262 dots like the NES's but with eight
  background modes, four layers, windows, colour arithmetic between
  two screens, a mode (7) that transforms a plane by a matrix a line,
  and HDMA, which rewrites registers every line from a table. Most of
  it is a line at a time in effect; some programs write in the middle
  of a line.
- **DMA, multiply and divide registers, a timed interrupt at any dot.**
- **Cartridges with processors in them**: the Super FX (a RISC
  processor that draws), the SA-1 (a second 65C816, faster than the
  first), DSP-1 to 4 (a NEC signal processor with a program ROM that
  must be dumped), the S-DD1 and SPC7110 (decompressors), the Cx4.
  Each is a description of its own, and a few dozen games need them.

**The new thing: two clocks that are not one crystal.** Every machine
here so far divides one oscillator, so all its times are exact
multiples of one unit. The SNES's sound side runs from a second
crystal with no fixed ratio to the first; real units differ by parts
in ten thousand, and a few games notice. The language's time is
rational to one base today. Two bases mean a stated ratio between
them (a nominal one is the honest choice: 24.576 MHz against
21.477272 MHz) and synchronising two processors that each run ahead
until they touch the shared ports. Running two processors lazily
against each other is something the PC never asked for and is the
real design problem: with it solved, the SA-1 and the Super FX are
the same problem again.

**Verdict.** Within reach after the NES, at perhaps three times its
work, most of it the video chips and the cartridge processors. Known
exactly: other emulators have described it to the clock and their
findings are public, and test ROMs exist. The emulator's speed is not
in doubt (3.58 MHz).

## The N64

A different kind of machine, and for three reasons a different kind
of project.

- **The processor is fast and big.** A 64-bit MIPS (VR4300) at 93.75
  MHz with a TLB, a five-stage pipeline, caches and an FPU. The isa is
  cleaner than the 386's and no harder to describe; the FPU is IEEE
  double, far simpler than the x87. But it makes some 60 M to 90 M
  instructions a second. The 386 here costs about 100 host
  instructions a guest instruction in its fast profile, at 5 M a
  second; a 486 at 30 M is already "enough, with little to spare"
  under Node. The N64 at these costs would run at a fraction of real
  time in a browser. It needs the compiled code to be several times
  cheaper an instruction, which MIPS helps with (no flags, fixed
  length, few faults) but does not give.

- **Its timing is not known to the cycle, and programs do not need
  it.** There are no captured cycle traces, the cache and pipeline
  timing is documented loosely, and games were written against a
  library and a frame, not against the dot. The project's premise, one
  description that is both the exact simulator and the fast emulator,
  with contracts between them, has little to hold on to: there is no
  agreed reference to be exact to. What can be exact is the
  instruction set, the devices' registers and the order of events,
  with timing "plausible", which is a weaker claim than any made here
  so far.

- **The graphics chip is the machine.** The RCP has a second processor
  (the RSP: a MIPS subset with a 128-bit vector unit, running
  microcode the game supplies) and a rasteriser (the RDP) with a
  programmable colour combiner and blender, texture filtering,
  coverage anti-aliasing and a depth buffer. Describing the RDP so
  that its pixels are the hardware's is a large work that one public
  effort has done (as a software rasteriser, then on a GPU's compute
  shaders), and it is slow by nature: every pixel of every triangle
  through several stages. As a description in this language it is
  possible in principle (it is arithmetic on a framebuffer) and would
  be far too slow as compiled today; the fast emulators translate
  microcode's intent to a GPU instead, which is no description of the
  hardware at all.

**Verdict.** The processor and the simple devices (the interfaces to
the cartridge, controllers, audio and video output) would fit and
would be a good test of a 64-bit isa and of a JIT on a RISC. A whole
N64 that plays games at speed is not a next step: it needs a much
cheaper compiled instruction, an answer to "exact to what", and a way
to describe a rasteriser that a host GPU can run. The last is a
research question of its own (a profile whose backend is a shader) and
the most interesting thing the machine asks.

(Taken up 2026-11-27: `research/n64`, and SPEC 7.1 and 12.4. Units
are now written as shader code and checked against the Rust.)

## Order

Game Boy, NES, then the SNES when two unrelated clocks and two lazy
processors have a design. The N64 after the emulator is several times
faster an instruction, and as a processor first.
