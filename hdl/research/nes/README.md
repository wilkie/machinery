# The NES: a design note

For review; nothing here is built. Facts about the machine are from
memory of its public documentation (the NESdev wiki) and are to be
checked against it as each part is described. Read
`research/gameboy` first: what the two share is said there.

## The machine (NTSC)

One crystal, 21.477272 MHz. The processor's clock is a twelfth
(1.789773 MHz), the video chip's dot a quarter (5.369318 MHz): three
dots a processor cycle, exactly.

| part | what it is |
|---|---|
| processor | Ricoh 2A03: a 6502 without decimal mode, with the sound chip and the controller ports on the same die. Every cycle is a bus access, read or write, also the ones that do nothing ("dummy" reads and writes, which devices see) |
| memory | 2 KB of work RAM, mirrored; 2 KB of video RAM for name tables, 32 bytes of palette, 256 bytes of OAM and 32 of secondary OAM in the video chip |
| video (PPU) | Ricoh 2C02: 256 by 240, 341 dots a line, 262 lines, one dot dropped every other frame. Background from name, attribute and pattern tables through shift registers; 64 sprites, 8 a line, evaluated in the line before; sprite-zero hit and overflow flags; scroll held in two 15-bit registers (`v`, `t`) written through shared ports; its own bus to the cartridge |
| sound (APU) | two pulses, a triangle, noise, a delta-modulation channel that reads samples from memory by stealing processor cycles; a frame counter; an interrupt |
| controllers | two shift registers, strobed and read a bit at a time |
| cartridge | on both buses: program ROM and RAM on the processor's, pattern ROM or RAM on the PPU's, and it wires the name tables' mirroring. A mapper switches banks and may count scanlines (by watching the PPU's address line A12) and interrupt |

PAL and the Dendy differ in the crystal, the divisors and the line
count: other `system`s of the same parts.

## What is harder than the Game Boy

- **Two buses, and a cartridge on both.** The PPU fetches its patterns
  through the cartridge every dot it draws, and mappers act on what
  they see there (MMC3 counts lines by A12's rises; MMC5 knows which
  fetch is which). So the PPU's fetches are bus transactions a
  component observes, not a private array read.
- **Every processor cycle is seen.** A device read twice by a dummy
  read is acknowledged twice (the PPU's status and data ports, the
  controller ports, mappers' registers). The Z80's and 386's
  descriptions already make their bus cycles in order; the 6502's
  must make the useless ones too, which its vectors check.
- **The DMC steals cycles** from the processor at a time of its own,
  and what the stolen cycle lands on matters (it can corrupt a
  controller read).
- **Open bus.** A read nothing answers returns what the bus last
  carried, and programs lean on it. The bus needs a remembered value,
  for both buses.
- **Mappers are many.** Hundreds exist; five or six (NROM, MMC1,
  UxROM, CNROM, MMC3, AxROM) carry most of the library.

## What exists to check it

- **The processor**: SingleStepTests' 6502 sets include the NES's
  variant, ten thousand cases an opcode with every cycle's bus
  activity, undocumented opcodes too.
- **The rest**: test ROMs. nestest (the processor, with a log to
  compare), Blargg's (the processor's timing, the PPU's vertical
  blank and sprite-zero timing, the APU, the DMC), mapper tests (MMC3's
  counter), and AccuracyCoin, a recent large collection of timing
  tests in one ROM. Free to redistribute.
- No system ROM exists: the machine has none. Free programs for a
  corpus exist (homebrew).

## What the language has, and what it lacks

As the Game Boy's note, and besides:

1. **A bus's last value.** `open io = 0xFF` exists for vectors' rigs;
   a bus in a system needs "what it last carried" as what an unanswered
   read returns. Small.
2. **A component that watches another's transactions.** The cartridge
   is the slave of the PPU's bus, so it sees the fetches by being
   asked; that is ordinary. What is new is the cost: the PPU's
   fetches cannot be `memory: direct` while a mapper counts them.
   A mapper that does not watch (most) leaves them direct. So
   directness is a property of the cartridge at run time, where today
   it is a property of the `mem` declaration.
3. **Cycle stealing.** The DMC holds the processor (RDY) for some
   cycles. The 386 board has `wait until ready` on its bus; whether
   that suffices for a hold that begins on the device's own clock is
   to be seen.
4. **A cartridge of many kinds**, more pressingly than the Game
   Boy's: the question there, with many more answers.

## The PPU

The Game Boy's note's argument, more strongly: a step a dot (A),
measured, with the profiles' concessions for speed. 5.37 M dots a
second, three a processor cycle. The sprite evaluation, the shift
registers and the fetch pattern are a fixed sequence by dot number, so
a `match` on the dot in `advance` is the description; the scroll
registers' increments are part of the same sequence.

Being lazy between the processor's touches is harder here than on the
Game Boy: a mapper's interrupt comes from the PPU's fetches, so the
PPU's "next event" includes the cartridge's. The deadline is then the
next A12 rise that could bring the counter to zero, which the PPU can
compute from its dot and its control register; or, more simply, the
PPU is never more than a line behind when the cartridge watches.

## Stages

1. **`isa N6502`** (the 2A03's) with its timing, against its vectors.
   A plain 6502 (with decimal mode) is then an isa it extends, or it
   extends that: to decide when written.
2. **A board**: the processor, RAM, the controller ports, a cartridge
   with no mapper, the bus with its last value. nestest by its log.
3. **The PPU** by dots, with its bus and the framebuffer. Blargg's
   PPU tests, sprite-zero and vertical-blank timing.
4. **The APU**, with the DMC's stealing. Blargg's APU tests.
5. **Mappers**: MMC1, UxROM, CNROM, MMC3 (with its counter's tests),
   AxROM.
6. **The emulator**: profiles, a corpus, the JIT on the 6502, the
   page. AccuracyCoin as the long check.

## Order between the two machines

The Game Boy first. It tests the dot-stepped video chip, the
framebuffer observable and the cartridge question on the easier
machine; the NES then adds the second bus, open bus and cycle stealing
to things already settled. The 6502 isa (stage 1 here) is independent
of all that and could be done at any time.

## Open questions

- Directness decided by the cartridge at run time: a mapper says
  whether it watches; or two builds?
- NTSC first, with PAL as a later system?
- The famous slips of the hardware (the PPU's odd-frame dot, the
  OAM address corruption, the DMC's controller glitch): all of them
  in `reference`, as the tests ask, or a stated few left out?
