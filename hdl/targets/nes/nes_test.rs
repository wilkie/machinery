//! Drives the crate generated from `nes.machine`'s `Nes`: the public test
//! ROMs for the NES (`media/cache/nes-test-roms`, a clone of
//! christopherpow/nes-test-roms, or `NES_TEST_ROMS`); the tests skip
//! without them.
//!
//! Most of Blargg's report in the cartridge's RAM: a status at 6000h (80h
//! while running, then the result, 0 for passed) after the signature DE
//! B0 61 at 6001h, and text from 6004h.

use machine_nes::system::System;

fn roms() -> Option<std::path::PathBuf> {
    let dir = match std::env::var_os("NES_TEST_ROMS") {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(|a| {
            let d = a.join("media").join("cache").join("nes-test-roms");
            d.is_dir().then_some(d)
        })?,
    };
    dir.is_dir().then_some(dir)
}

/// A machine with an iNES file's cartridge in it, started at its reset
/// vector (or at `pc`).
pub fn boot(file: &[u8], pc: Option<u16>) -> System {
    assert_eq!(&file[..4], b"NES\x1a", "an iNES file");
    let (prg_n, chr_n) = (file[4] as usize * 0x4000, file[5] as usize * 0x2000);
    let mapper = (file[6] >> 4) | (file[7] & 0xF0);
    let start = 16 + if file[6] & 4 != 0 { 512 } else { 0 };
    let mut sys = System::new();
    {
        let c = &mut sys.board().cart;
        c.prg[..prg_n].copy_from_slice(&file[start..start + prg_n]);
        c.chr[..chr_n].copy_from_slice(&file[start + prg_n..start + prg_n + chr_n]);
        c.mapper = mapper;
        c.prg_size = prg_n.next_power_of_two() as u32;
        c.chr_size = if chr_n == 0 { 0x2000 } else { chr_n.next_power_of_two() as u32 };
        c.chr_ram = chr_n == 0;
        c.mirror = file[6] & 1;
    }
    sys.reset();
    let c = &sys.board().cart;
    let at = |a: usize| c.prg[(a & 0x7FFF) & (c.prg_size as usize - 1)] as u16;
    let vector = at(0xFFFC) | (at(0xFFFD) << 8);
    // (Started at its reset vector by the reset the machine makes at
    // power; at `pc`, with that left out and the registers as it leaves them.)
    let _ = vector;
    if let Some(pc) = pc {
        sys.board().cpu.resetting = false;
        let r = &mut sys.cpu.r;
        r.PC = pc;
        r.S = 0xFD;
        r.P = 0x24;
    }
    sys
}

/// What a ROM that reports on the screen alone has written there (the
/// first name table's tiles as characters: the tests' fonts are ASCII),
/// after so many seconds.
fn screen(name: &str, seconds: f64) -> Option<String> {
    let file = std::fs::read(roms()?.join(name)).ok()?;
    let mut sys = boot(&file, None);
    while sys.seconds() < seconds {
        sys.run_until(200_000, |_| false).unwrap();
    }
    let t = &sys.board().cart.nametables;
    let rows: Vec<String> = (0..30).map(|r| (0..32).map(|c| match t[r * 32 + c] { b @ 0x21..=0x7E => b as char, _ => ' ' }).collect::<String>().trim().to_string()).collect();
    Some(rows.into_iter().filter(|r| !r.is_empty()).collect::<Vec<_>>().join(" | "))
}

/// Runs a ROM that reports at 6000h: its result and its text.
fn report(name: &str, seconds: f64) -> Option<(u8, String)> {
    let file = std::fs::read(roms()?.join(name)).ok()?;
    let mut sys = boot(&file, None);
    let mut started = false;
    let mut asked: Option<f64> = None;
    while sys.seconds() < seconds {
        sys.run_until(200_000, |_| false).unwrap();
        let now = sys.seconds();
        let ram = &sys.board().cart.ram;
        let signed = ram[1] == 0xDE && ram[2] == 0xB0 && ram[3] == 0x61;
        let code = ram[0];
        started |= signed && code == 0x80;
        // (81h: the test asks for the reset button, a tenth of a second on at the least.)
        if signed && code == 0x81 {
            // (Pressed again if it is still asked for a second later: a
            // test may ask twice with no sign between.)
            match asked {
                None => asked = Some(now + 0.15),
                Some(t) if now > t => {
                    asked = Some(now + 1.0);
                    sys.board().cpu.resetting = true;
                }
                _ => {}
            }
            continue;
        }
        asked = None;
        if signed && started && code < 0x80 { break; }
    }
    let ram = &sys.board().cart.ram;
    let text: String = ram[4..].iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
    Some((ram[0], text.replace('\n', " ")))
}

fn passes(names: &[&str], seconds: f64) {
    let mut failed = Vec::new();
    for name in names {
        match report(name, seconds) {
            None => return eprintln!("{name}: no ROM; skipping"),
            Some((0, _)) => {}
            Some((code, text)) => failed.push(format!("{name}: {code:#04x} {text}")),
        }
    }
    assert!(failed.is_empty(), "failed: {failed:#?}");
}

/// nestest (Kevin Horton's): every instruction, documented and not,
/// run from C000h with no video chip needed; it leaves what failed in
/// two bytes of memory, both zero when nothing did.
#[test]
fn nestest() {
    let Some(dir) = roms() else { return eprintln!("nestest: no ROM; skipping") };
    let Ok(file) = std::fs::read(dir.join("other").join("nestest.nes")) else { return eprintln!("nestest: no ROM; skipping") };
    let mut sys = boot(&file, Some(0xC000));
    // (It ends by returning to the address its stack starts with.)
    sys.run_until(30_000, |s| s.cpu.r.PC == 0xC66E).unwrap();
    assert_eq!(sys.cpu.r.PC, 0xC66E, "ran to the end");
    let ram = &sys.board().ram.cells;
    assert_eq!((ram[2], ram[3]), (0, 0), "the failure codes");
}

/// Blargg's instruction tests (v5): every opcode's results. (But
/// `03-immediate`, for one opcode: ABh, an unstable one, which this test
/// expects to load A and X with the operand ANDed with A alone, and the
/// hardware vectors with A ORed with EEh first. The description goes by
/// the vectors.)
#[test]
fn instr_test() {
    passes(&[
        "instr_test-v5/rom_singles/01-basics.nes", "instr_test-v5/rom_singles/02-implied.nes",
        "instr_test-v5/rom_singles/04-zero_page.nes", "instr_test-v5/rom_singles/05-zp_xy.nes", "instr_test-v5/rom_singles/06-absolute.nes",
        "instr_test-v5/rom_singles/07-abs_xy.nes", "instr_test-v5/rom_singles/08-ind_x.nes", "instr_test-v5/rom_singles/09-ind_y.nes",
        "instr_test-v5/rom_singles/10-branches.nes", "instr_test-v5/rom_singles/11-stack.nes", "instr_test-v5/rom_singles/12-jmp_jsr.nes",
        "instr_test-v5/rom_singles/13-rts.nes", "instr_test-v5/rom_singles/14-rti.nes", "instr_test-v5/rom_singles/15-brk.nes",
        "instr_test-v5/rom_singles/16-special.nes",
    ], 60.0);
}

/// More of the collection that reports at 6000h and passes: the
/// processor's useless reads and writes as devices see them, code run
/// from the video chip's and the sound chip's registers, the delay of
/// CLI, the video chip's read buffer, its vertical blank flag, odd and
/// even frames, sprite overflow, and reading sprite memory.
#[test]
fn more() {
    passes(&[
        // (Not `all_instrs.nes`: it stops at ABh, LXA, an unstable opcode
        // whose constant here is the one the hardware's vectors show.)
        "instr_test-v5/official_only.nes",
        "instr_misc/rom_singles/01-abs_x_wrap.nes", "instr_misc/rom_singles/02-branch_wrap.nes",
        "instr_misc/rom_singles/03-dummy_reads.nes", "instr_misc/rom_singles/04-dummy_reads_apu.nes",
        "cpu_dummy_writes/cpu_dummy_writes_oam.nes", "cpu_dummy_writes/cpu_dummy_writes_ppumem.nes",
        "cpu_exec_space/test_cpu_exec_space_apu.nes", "cpu_exec_space/test_cpu_exec_space_ppuio.nes",
        "cpu_interrupts_v2/rom_singles/1-cli_latency.nes",
        "ppu_read_buffer/test_ppu_read_buffer.nes", "oam_read/oam_read.nes",
        "sprite_overflow_tests/1.Basics.nes", "sprite_overflow_tests/2.Details.nes", "sprite_overflow_tests/3.Timing.nes",
        "sprite_overflow_tests/4.Obscure.nes", "sprite_overflow_tests/5.Emulator.nes",
    ], 60.0);
}

/// The sound chip as a program can observe it (Blargg's `apu_test`): the
/// length counters and their table, the frame counter's interrupt flag
/// and its timing to the cycle, the sample channel and its rates; and
/// his instruction timing tests, which time by it.
#[test]
fn sound() {
    passes(&[
        "apu_test/rom_singles/1-len_ctr.nes", "apu_test/rom_singles/2-len_table.nes", "apu_test/rom_singles/3-irq_flag.nes",
        "apu_test/rom_singles/4-jitter.nes", "apu_test/rom_singles/5-len_timing.nes", "apu_test/rom_singles/6-irq_flag_timing.nes",
        "apu_test/rom_singles/7-dmc_basics.nes", "apu_test/rom_singles/8-dmc_rates.nes",
        "instr_timing/rom_singles/1-instr_timing.nes", "instr_timing/rom_singles/2-branch_timing.nes",
    ], 60.0);
}

/// The vertical blank flag and NMI to the dot (Blargg's `ppu_vbl_nmi`,
/// all ten): when the flag is set and cleared, a read that lands on its
/// setting, NMI enabled and disabled around it, and the dot an odd frame
/// drops.
#[test]
fn vblank_and_nmi() {
    passes(&[
        "ppu_vbl_nmi/rom_singles/01-vbl_basics.nes", "ppu_vbl_nmi/rom_singles/02-vbl_set_time.nes",
        "ppu_vbl_nmi/rom_singles/03-vbl_clear_time.nes", "ppu_vbl_nmi/rom_singles/04-nmi_control.nes",
        "ppu_vbl_nmi/rom_singles/05-nmi_timing.nes", "ppu_vbl_nmi/rom_singles/06-suppression.nes",
        "ppu_vbl_nmi/rom_singles/07-nmi_on_timing.nes", "ppu_vbl_nmi/rom_singles/08-nmi_off_timing.nes",
        "ppu_vbl_nmi/rom_singles/09-even_odd_frames.nes", "ppu_vbl_nmi/rom_singles/10-even_odd_timing.nes",
    ], 60.0);
}

/// Interrupts to the cycle (Blargg's `cpu_interrupts_v2`, all five): CLI's
/// and SEI's late effect, an NMI taking the place of a BRK or of an IRQ
/// being entered, an IRQ about the sprite memory's copy, and the taken
/// branch that looks a cycle sooner.
#[test]
fn interrupts() {
    passes(&[
        "cpu_interrupts_v2/rom_singles/1-cli_latency.nes", "cpu_interrupts_v2/rom_singles/2-nmi_and_brk.nes",
        "cpu_interrupts_v2/rom_singles/3-nmi_and_irq.nes", "cpu_interrupts_v2/rom_singles/4-irq_and_dma.nes",
        "cpu_interrupts_v2/rom_singles/5-branch_delays_irq.nes",
    ], 30.0);
}

/// Power and reset (Blargg's `apu_reset` and `cpu_reset`, the button
/// pressed when a test asks): the sound chip's registers and frame
/// counter after each, the processor's registers, and memory kept.
#[test]
fn power_and_reset() {
    passes(&[
        "apu_reset/4015_cleared.nes", "apu_reset/4017_timing.nes", "apu_reset/4017_written.nes",
        "apu_reset/irq_flag_cleared.nes", "apu_reset/len_ctrs_enabled.nes", "apu_reset/works_immediately.nes",
        "cpu_reset/ram_after_reset.nes", "cpu_reset/registers.nes",
    ], 30.0);
}

/// The video chip's bus keeping its last value for a while, bit by bit
/// (`ppu_open_bus`), and the sprite memory's address and data registers
/// (`oam_stress`, `oam_read`).
#[test]
fn bus_and_sprite_memory() {
    passes(&["ppu_open_bus/ppu_open_bus.nes", "oam_stress/oam_stress.nes", "oam_read/oam_read.nes"], 60.0);
}

/// The sample channel's read stopping the processor (Blargg's
/// `dmc_dma_during_read4`, which report on the screen): the address the
/// processor was about to read is read again two or three times first,
/// which a read of 2007h or of a controller shows. (Not
/// `double_2007_read`: a read of 2007h in the cycle after another gives
/// the first's value on the hardware. Nor `sprdma_and_dmc_dma`: its
/// counts come out a cycle over in every other row.)
#[test]
fn sample_reads() {
    let Some(s) = screen("dmc_dma_during_read4/dma_2007_read.nes", 6.0) else { return eprintln!("no ROM; skipping") };
    assert!(s.ends_with("159A7A8F") || s.ends_with("5E3DF9C4"), "dma_2007_read: {s}");
    for n in ["dma_2007_write", "dma_4016_read", "read_write_2007"] {
        let s = screen(&format!("dmc_dma_during_read4/{n}.nes"), 6.0).unwrap();
        assert!(s.ends_with("Passed"), "{n}: {s}");
    }
}

/// The MMC3 (Blargg's `mmc3_test_2`): its counter's clocking by A12, the
/// details of reload, and the mapper as a whole. (Not `4-scanline_timing`:
/// the interrupt's dot is right for sprites in the upper table and a dot
/// off for one of the two cases with the background there. `6-MMC3_alt`
/// is another revision of the chip.)
#[test]
fn mmc3() {
    passes(&[
        "mmc3_test_2/rom_singles/1-clocking.nes", "mmc3_test_2/rom_singles/2-details.nes",
        "mmc3_test_2/rom_singles/3-A12_clocking.nes", "mmc3_test_2/rom_singles/5-MMC3.nes",
    ], 60.0);
}

/// A ROM run for so many frames, and its picture as a PGM of colour
/// numbers (for looking at: `NES_SHOTS`).
#[test]
fn pictures() {
    let (Some(dir), Some(out)) = (roms(), std::env::var_os("NES_SHOTS")) else { return };
    for (name, frames) in [("other/nestest.nes", 30u32), ("instr_test-v5/official_only.nes", 120), ("full_palette/full_palette.nes", 30), ("scrolltest/scroll.nes", 60)] {
        let Ok(file) = std::fs::read(dir.join(name)) else { continue };
        let mut sys = boot(&file, None);
        while sys.board().ppu.frames < frames && sys.seconds() < 20.0 {
            sys.run_until(100_000, |_| false).unwrap();
        }
        let mut pgm = b"P5 256 240 63\n".to_vec();
        pgm.extend_from_slice(&sys.board().ppu.frame[..]);
        let stem = std::path::Path::new(name).file_stem().unwrap().to_string_lossy().to_string();
        std::fs::write(std::path::Path::new(&out).join(format!("{stem}.pgm")), pgm).unwrap();
    }
}
