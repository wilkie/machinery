//! Drives the crate generated from `gb.machine`'s `GameBoy`: Blargg's
//! test ROMs, which report over the serial port ("Passed", or what
//! failed). The ROMs are free and are not in the repository
//! (`media/cache/gb-test-roms`, a clone of retrio/gb-test-roms, or
//! `GB_TEST_ROMS`); the tests skip without them.

use machine_game_boy::system::System;

fn roms() -> Option<std::path::PathBuf> {
    let dir = match std::env::var_os("GB_TEST_ROMS") {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(|a| {
            let d = a.join("media").join("cache").join("gb-test-roms");
            d.is_dir().then_some(d)
        })?,
    };
    dir.is_dir().then_some(dir)
}

/// The machine as the boot ROM leaves it, with `rom` in the cartridge.
fn boot(rom: &[u8]) -> System {
    let mut sys = System::new();
    let n = rom.len().min(0x800000);
    sys.board().cart.rom[..n].copy_from_slice(&rom[..n]);
    sys.reset();
    let r = &mut sys.cpu.r;
    r.AF = 0x01B0; r.BC = 0x0013; r.DE = 0x00D8; r.HL = 0x014D; r.SP = 0xFFFE; r.PC = 0x0100;
    // (The video chip is on, as the boot ROM leaves it.)
    sys.board().lcd.lcdc = 0x91;
    sys.board().lcd.bgp = 0xFC;
    sys
}

/// What the serial port has sent.
fn sent(sys: &mut System) -> String {
    let s = &sys.board().serial;
    let n = (s.count as usize).min(4096);
    String::from_utf8_lossy(&s.sent[..n]).into_owned()
}

/// Runs a ROM until it says it passed or failed, or for `seconds`.
fn run(name: &str, seconds: f64) -> Option<String> {
    let path = roms()?.join(name);
    let rom = std::fs::read(&path).ok()?;
    let mut sys = boot(&rom);
    while sys.seconds() < seconds {
        sys.run_until(1_000_000, |_| false).unwrap();
        let out = sent(&mut sys);
        if out.contains("Passed") || out.contains("Failed") { break; }
    }
    Some(sent(&mut sys))
}

fn passes(name: &str, seconds: f64) {
    match run(name, seconds) {
        None => eprintln!("{name}: no ROM; skipping"),
        Some(out) => assert!(out.contains("Passed"), "{name}: {out:?}"),
    }
}

#[test]
fn cpu_instrs_01_special() { passes("cpu_instrs/individual/01-special.gb", 30.0); }
#[test]
fn cpu_instrs_02_interrupts() { passes("cpu_instrs/individual/02-interrupts.gb", 30.0); }
#[test]
fn cpu_instrs_03_op_sp_hl() { passes("cpu_instrs/individual/03-op sp,hl.gb", 30.0); }
#[test]
fn cpu_instrs_04_op_r_imm() { passes("cpu_instrs/individual/04-op r,imm.gb", 30.0); }
#[test]
fn cpu_instrs_05_op_rp() { passes("cpu_instrs/individual/05-op rp.gb", 30.0); }
#[test]
fn cpu_instrs_06_ld_r_r() { passes("cpu_instrs/individual/06-ld r,r.gb", 30.0); }
#[test]
fn cpu_instrs_07_jumps() { passes("cpu_instrs/individual/07-jr,jp,call,ret,rst.gb", 30.0); }
#[test]
fn cpu_instrs_08_misc() { passes("cpu_instrs/individual/08-misc instrs.gb", 30.0); }
#[test]
fn cpu_instrs_09_op_r_r() { passes("cpu_instrs/individual/09-op r,r.gb", 60.0); }
#[test]
fn cpu_instrs_10_bit_ops() { passes("cpu_instrs/individual/10-bit ops.gb", 60.0); }
#[test]
fn cpu_instrs_11_op_a_hl() { passes("cpu_instrs/individual/11-op a,(hl).gb", 90.0); }
#[test]
fn instr_timing() { passes("instr_timing/instr_timing.gb", 30.0); }
#[test]
fn mem_timing_01_read() { passes("mem_timing/individual/01-read_timing.gb", 30.0); }
#[test]
fn mem_timing_02_write() { passes("mem_timing/individual/02-write_timing.gb", 30.0); }
#[test]
fn mem_timing_03_modify() { passes("mem_timing/individual/03-modify_timing.gb", 30.0); }
/// dmg-acid2 (Matt Currie's, MIT): a face drawn with the background, the
/// window and sprites of both sizes, each feature wrong showing as a
/// blemish. The picture is compared with the test's own reference, dot
/// for dot. (`media/cache/dmg-acid2`: the ROM, and the reference as
/// shades; or `DMG_ACID2`.)
#[test]
fn dmg_acid2() {
    let dir = match std::env::var_os("DMG_ACID2") {
        Some(d) => std::path::PathBuf::from(d),
        None => match std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(|a| {
            let d = a.join("media").join("cache").join("dmg-acid2");
            d.is_dir().then_some(d)
        }) {
            Some(d) => d,
            None => return eprintln!("dmg-acid2: no ROM; skipping"),
        },
    };
    let (Ok(rom), Ok(want)) = (std::fs::read(dir.join("dmg-acid2.gb")), std::fs::read(dir.join("reference-dmg.bin"))) else {
        return eprintln!("dmg-acid2: no ROM; skipping");
    };
    let mut sys = boot(&rom);
    while sys.board().lcd.frames < 30 {
        sys.run_until(100_000, |_| false).unwrap();
    }
    let got = sys.board().lcd.frame.to_vec();
    if let Some(dir) = std::env::var_os("GB_SHOTS") {
        let mut out = b"P5 160 144 255\n".to_vec();
        out.extend(got.iter().map(|s| 255 - s * 85));
        std::fs::write(std::path::Path::new(&dir).join("dmg-acid2.pgm"), out).unwrap();
    }
    let wrong = got.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert_eq!(wrong, 0, "{wrong} of 23040 dots differ from the reference");
}

/// Mooneye's acceptance tests (Joonas Javanainen's, MIT;
/// `media/cache/mooneye/mts-*`, or `MOONEYE`): each ends at an `LD B,B`
/// with the Fibonacci numbers in its registers when it passed. These
/// are the ones that pass: the processor's and the interrupts' timing to
/// the machine cycle, the timer and its quirks, OAM DMA and what the bus
/// carries during it,
/// and the video chip's modes to the dot (ten of its twelve tests).
///
/// Not yet (of the DMG's): `oam_dma_start`, `ret_cc_timing`, the serial
/// clock's alignment, the registers' values at boot beyond the
/// processor's, and of the video chip's `lcdon_write_timing` and
/// `stat_lyc_onoff`.
#[test]
fn mooneye() {
    const PASS: &[&str] = &[
        "add_sp_e_timing", "bits/mem_oam", "bits/reg_f", "bits/unused_hwio-GS", "boot_div-dmgABCmgb", "boot_regs-dmgABC",
        "call_cc_timing", "call_cc_timing2", "call_timing", "call_timing2", "di_timing-GS", "div_timing", "ei_sequence",
        "ei_timing", "halt_ime0_ei", "halt_ime0_nointr_timing", "halt_ime1_timing", "halt_ime1_timing2-GS",
        "if_ie_registers", "instr/daa", "interrupts/ie_push", "intr_timing", "jp_cc_timing", "jp_timing",
        "ld_hl_sp_e_timing", "oam_dma/basic", "oam_dma/reg_read", "oam_dma_restart", "oam_dma_timing", "pop_timing",
        "ppu/hblank_ly_scx_timing-GS", "ppu/intr_1_2_timing-GS", "ppu/intr_2_0_timing", "ppu/intr_2_mode0_timing",
        "ppu/intr_2_mode0_timing_sprites", "ppu/intr_2_mode3_timing", "ppu/intr_2_oam_ok_timing", "ppu/lcdon_timing-GS",
        "ppu/stat_irq_blocking", "ppu/vblank_stat_intr-GS", "push_timing", "rapid_di_ei",
        "ret_timing", "reti_intr_timing", "reti_timing", "rst_timing", "timer/div_write", "timer/rapid_toggle",
        "timer/tim00", "timer/tim00_div_trigger", "timer/tim01", "timer/tim01_div_trigger", "timer/tim10",
        "timer/tim10_div_trigger", "timer/tim11", "timer/tim11_div_trigger", "timer/tima_reload",
        "timer/tima_write_reloading", "timer/tma_write_reloading",
    ];
    moon("acceptance", PASS);
}

/// The suite's mapper tests (`emulator-only`): MBC1's registers, its
/// modes and its sizes of ROM and RAM, and MBC5's sizes. (Not its
/// multicart, and not MBC2, which is not described.)
#[test]
fn mooneye_mappers() {
    moon("emulator-only", &[
        "mbc1/bits_bank1", "mbc1/bits_bank2", "mbc1/bits_mode", "mbc1/bits_ramg", "mbc1/ram_256kb", "mbc1/ram_64kb",
        "mbc1/rom_16Mb", "mbc1/rom_1Mb", "mbc1/rom_2Mb", "mbc1/rom_4Mb", "mbc1/rom_512kb", "mbc1/rom_8Mb",
        "mbc5/rom_16Mb", "mbc5/rom_1Mb", "mbc5/rom_2Mb", "mbc5/rom_32Mb", "mbc5/rom_4Mb", "mbc5/rom_512kb", "mbc5/rom_64Mb", "mbc5/rom_8Mb",
    ]);
}

fn moon(part: &str, pass: &[&str]) {
    let root = match std::env::var_os("MOONEYE") {
        Some(d) => std::path::PathBuf::from(d).join(part),
        None => {
            let found = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(|a| {
                let d = a.join("media").join("cache").join("mooneye");
                std::fs::read_dir(&d).ok()?.filter_map(|e| e.ok()).map(|e| e.path().join(part)).find(|p| p.is_dir())
            });
            match found {
                Some(d) => d,
                None => return eprintln!("mooneye: no ROMs; skipping"),
            }
        }
    };
    let mut failed = Vec::new();
    for name in pass {
        let Ok(rom) = std::fs::read(root.join(format!("{name}.gb"))) else { return eprintln!("mooneye: no {name}; skipping") };
        let mut sys = boot(&rom);
        // (The divider as the boot ROM leaves it.)
        sys.board().timer.div = 0xABCC;
        let at_end = |s: &mut System| {
            let pc = s.cpu.r.PC as usize;
            let c = &s.board().cart;
            let at = if pc < 0x4000 { pc } else { ((c.bank as usize & c.rom_mask as usize) << 14) | (pc & 0x3FFF) };
            pc < 0x8000 && c.rom[at] == 0x40
        };
        let mut done = false;
        while sys.seconds() < 30.0 && !done {
            sys.run_until(200_000, |s| at_end(s)).unwrap();
            done = at_end(&mut sys);
        }
        let r = &sys.cpu.r;
        if !(done && r.BC == 0x0305 && r.DE == 0x080D && r.HL == 0x1522) { failed.push(*name); }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}

/// Blargg's sound tests, which leave their verdict in the cartridge's
/// RAM (a result at A000h, 0 for passed, after the signature DE B0 61).
/// The ones that pass: the registers, the length counters, triggers,
/// the sweep and its corners, and the chip's state across its power
/// bit. (Not the three of the wave RAM while its channel plays, 09, 10
/// and 12: the DMG lets a read or write through only in certain clocks.)
#[test]
fn dmg_sound() {
    let Some(dir) = roms() else { return eprintln!("dmg_sound: no ROMs; skipping") };
    let mut failed = Vec::new();
    for name in ["01-registers", "02-len ctr", "03-trigger", "04-sweep", "05-sweep details", "06-overflow on trigger", "07-len sweep period sync", "08-len ctr during power", "11-regs after power"] {
        let Ok(rom) = std::fs::read(dir.join("dmg_sound").join("rom_singles").join(format!("{name}.gb"))) else { return eprintln!("dmg_sound: no {name}; skipping") };
        let mut sys = boot(&rom);
        let mut code = 0x80u8;
        while sys.seconds() < 60.0 {
            sys.run_until(1_000_000, |_| false).unwrap();
            let ram = &sys.board().cart.ram;
            if ram[1] == 0xDE && ram[2] == 0xB0 && ram[3] == 0x61 && ram[0] != 0x80 { code = ram[0]; break; }
        }
        if code != 0 {
            let ram = &sys.board().cart.ram;
            let text: String = ram[4..].iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
            failed.push(format!("{name}: {code:#04x} {}", text.replace('\n', " ")));
        }
    }
    assert!(failed.is_empty(), "failed: {failed:#?}");
}

#[test]
fn halt_bug() {
    // (This one reports on the screen alone: it is run for what it does
    // to the machine, not judged.)
    let _ = run("halt_bug.gb", 5.0);
}
