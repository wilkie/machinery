//! Drives the crate generated from `n64.machine`'s `N64`: Dillon's N64 tests (`media/cache/
//! n64-tests-roms`, the release's "simpleboot" ROMs, or `N64_TEST_ROMS`; the tests skip without
//! them) on the board. Each tests one instruction over many cases, which it fetches from the
//! cartridge by the peripheral interface's copy, and leaves its verdict in r30: -1 when all passed,
//! else the number of the case that failed.
//!
//! No boot code is run (the console's is Nintendo's; the suite says an emulator may skip it): the
//! megabyte after the cartridge's first 1000h is put at 1000h in memory, as the boot code would,
//! and the processor starts at the address the header gives.
use machine_n64::system::System;

fn roms() -> Option<std::path::PathBuf> {
    let dir = match std::env::var_os("N64_TEST_ROMS") {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().find_map(|a| {
            let d = a.join("media").join("cache").join("n64-tests-roms");
            d.is_dir().then_some(d)
        })?,
    };
    dir.is_dir().then_some(dir)
}

/// A machine with the cartridge in it, as the boot code leaves one.
pub fn boot(rom: &[u8]) -> System {
    let mut sys = System::new();
    let b = sys.board();
    b.pi.rom[..rom.len()].copy_from_slice(rom);
    let n = rom.len().min(0x101000) - 0x1000;
    b.rdram.cells[0x1000..0x1000 + n].copy_from_slice(&rom[0x1000..0x1000 + n]);
    sys.reset();
    sys.cpu.r.PC = ((u32::from_be_bytes([rom[8], rom[9], rom[10], rom[11]]) as i32) as i64) as u64;
    sys
}

#[test]
fn dillon() {
    let Some(dir) = roms() else { return eprintln!("no ROMs; skipping") };
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "z64")).collect();
    names.sort();
    let mut failed = Vec::new();
    for p in &names {
        let mut sys = boot(&std::fs::read(p).unwrap());
        let made = sys.run_until(50_000_000, |s| s.cpu.r.R[30] != 0).unwrap_or(0);
        let name = p.file_stem().unwrap().to_string_lossy().replace("_simpleboot", "");
        match sys.cpu.r.R[30] {
            u64::MAX => println!("{name}: passed ({made} instructions, {:.3} s of the machine's time)", sys.seconds()),
            0 => failed.push(format!("{name}: no verdict after {made} instructions")),
            n => failed.push(format!("{name}: case {n} failed")),
        }
    }
    assert!(failed.is_empty(), "failed: {failed:#?}");
}
