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
    let n = rom.len().min(0x8000);
    sys.board().cart.cells[..n].copy_from_slice(&rom[..n]);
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

#[test]
fn halt_bug() {
    // (This one reports on the screen alone: it is run for what it does
    // to the machine, not judged.)
    let _ = run("halt_bug.gb", 5.0);
}
