# The Game Boy: a design note

For review; nothing here is built. Facts about the machine are from
memory of its public documentation (Pan Docs and the test suites'
notes) and are to be checked against them as each part is described.

## Why this machine

Everything in the language so far was shaped by one family, the PC. The
Game Boy is the smallest machine that asks what the PC does not: a
video chip whose timing the program sees dot by dot. It has one
processor, one fixed screen, four simple sound channels, and public
tests that check it to the cycle.

## The machine (DMG)

One crystal, 4.194304 MHz. Everything divides it.

| part | what it is |
|---|---|
| processor | Sharp SM83: the 8080's registers, some of the Z80's instructions, its own (`LDH`, `SWAP`, `STOP`); no IX, IY, shadow set or I/O space. A machine cycle is 4 clocks; every instruction is whole machine cycles, each a bus access or an internal one |
| memory | 8 KB of work RAM, 8 KB of video RAM, 160 bytes of sprite attributes (OAM), 127 bytes of high RAM, a 256-byte boot ROM mapped until a write at FF50 |
| video (PPU) | 160 by 144, four shades. 456 dots a line, 154 lines, 59.73 frames a second. A line is OAM scan (80 dots), drawing (172 to 289, by sprites, window and scroll), horizontal blank (the rest); ten lines of vertical blank. Background, window, 40 sprites, 10 a line |
| sound (APU) | two pulse channels (one with sweep), a wave channel (32 four-bit samples), a noise channel (an LFSR); a frame sequencer at 512 Hz for length, envelope and sweep; stereo mixing |
| timer | a 16-bit divider of the clock; TIMA counts a chosen bit's falling edge, reloads from TMA and interrupts a machine cycle after it overflows |
| serial | a shift register, clocked by itself or the other side |
| joypad | eight keys in two selectable rows |
| interrupts | five (vertical blank, STAT, timer, serial, joypad), a flags and an enable register |
| cartridge | ROM alone, or a mapper: MBC1, MBC3 (with a clock), MBC5 cover nearly everything; RAM, sometimes kept by a battery |

## What exists to check it

- **The processor**: SingleStepTests has a set for the SM83, a
  thousand cases an opcode with the bus activity cycle by cycle, of the
  kind the Z80, 286 and 386 here are checked by. `machine vectors`
  as it is.
- **The rest**: test ROMs. Blargg's (instructions, their timing,
  memory timing, sound), Mooneye's (the timer, interrupts, OAM and
  video RAM blocking, the PPU's mode timing, to the machine cycle),
  dmg-acid2 (the picture), the Mealybug Tearoom tests (register writes
  in the middle of a line). They are free to redistribute; they say
  they passed by a register pattern or a picture, which the harness
  can read.
- **No non-free ROM is needed**: the boot ROM is copyrighted and is
  kept out of the repository as the PC's are; its effect is a known
  state (registers, the divider's value, the video registers), which a
  `reset` can set directly. Free games and demos for a corpus exist
  (homebrew).

## What the language has, and what it lacks

Has, and used as it is:

- The isa level, with `fetch => serial` timing, as the Z80's: an
  instruction is its machine cycles in turn. The SM83 is a new `isa`
  (too far from the Z80 to extend it: an extension can add and
  override, not remove, and the SM83 lacks half the Z80).
- Components with `model` bodies, clocks divided from one crystal,
  buses, interrupt lines, `mem` with `direct`, saved state, the
  corpus, profiles and their contracts, both backends.
- The mapper as a component between the bus and the ROM.

Lacks:

1. **A picture that is not the PC's.** `picture` contracts compare in
   character cells of a VGA frame. Needed: a framebuffer observable of
   a stated size (160 by 144 of 2-bit shades), compared whole or
   within so many dots.
2. **A device the processor sees within the line.** See the next
   section: this is the question the machine is here to answer.
3. **Bus conflicts as timing.** While the PPU draws, video RAM reads
   FF; during OAM scan and drawing, OAM does. That is a device
   answering by its own state, which handlers do; and the DMG's OAM
   corruption bug, which is a handler with a side effect. No new
   language, but `memory: direct` cannot bypass these memories.
4. **A cartridge as a part chosen at run time.** A system today names
   its components. A cartridge's mapper is read from its header. Either
   one system a mapper (`GameBoyMbc1`, ...), or a component with a
   `kind` state that behaves as any of them. The second is simpler and
   costs a `match` an access.
5. **Sound out.** The APU makes samples at the machine's clock; the PC
   work has `sound` observed and compared, and no player in the page.
   The same gap as the PC's, not a new one.

## The PPU: three ways to describe it

The processor can read the mode and the line (STAT, LY), is
interrupted by them, is refused video RAM by them, and writes scroll,
palette and control registers that take effect at the dot they land
on. The drawing mode's length depends on what is drawn. So the PPU's
state at any dot is observable.

**A. A step a dot.** `advance` runs the PPU's own machine (the fetcher,
the two FIFOs, the sprite comparators) one dot at a time: 70,224 dots
a frame, 4.2 M a second. This is what the hardware does and what the
tests check. The lazy catch-up the PC devices use applies unchanged:
the PPU is advanced only when the processor touches it or its next
event (a mode change, an interrupt) is due, and then runs dots in a
loop without the processor in between.

**B. A line at a time, split at writes.** The line is drawn when it
ends, from a list of the register writes that landed in it and their
dots; the mode's lengths are computed by formula. Faster, and how many
emulators pass most tests. It makes the formula the description, not
the mechanism, and the last tests (Mealybug) are about where the
formula is wrong.

**C. Both, as the profiles are.** A is the device. A fast profile
concedes: `devices: lazy` already lets a device run late by a stated
time; a PPU that is advanced whole lines when nothing touched it
within the line is the same concession with an exact fallback.

Proposed: **A, and measure.** It is the honest description, the
catch-up loop is a tight loop over a small state, and 4.2 M dots a
second is small beside the 386's work (the host makes some 30 M guest
instructions a second there). If it is too slow in the browser, C is
an emulator's concession in the open, as the rest are. B is not
proposed.

What A needs of the language: nothing certain. Possibly a `for`
over dots in `advance` that the generator compiles well (it does for
the VGA's lines), and the device's next deadline computed cheaply
(the mode's end; an interrupt's dot), which `steady` and the
deadline machinery already express.

## Stages

1. **`isa SM83`** with its timing, against its vectors (all of them,
   with bus activity).
2. **A board**: the processor, the memories, the timer, the interrupt
   registers, the joypad, the serial port as a text output. Blargg's
   instruction and timing tests, Mooneye's timer and interrupt tests,
   which report over the serial port or by registers: no picture yet.
3. **The PPU** by dots, and the framebuffer observable. dmg-acid2,
   Mooneye's PPU tests; then Mealybug's.
4. **The mappers**: MBC1, MBC3, MBC5, with their tests.
5. **The APU**, with Blargg's sound tests.
6. **The emulator**: profiles, a corpus of free programs, the JIT on
   the SM83, the page.

Stage 3 is where the language is tested; stages 1 and 2 should need
nothing new.

## Not here

The Game Boy Color (a second speed, more memory, colour palettes, a
second video RAM bank, HDMA) is the same machine with more: a later
`system`, and for the processor nothing. The Super Game Boy and the
link cable between two machines are not considered.

## Open questions

- A cartridge as one component of several kinds, or a system a mapper?
- The boot ROM: start from the state it leaves (proposed), or run a
  free replacement (some exist)?
- The picture contract's unit for a small screen: dots that differ, a
  frame?
