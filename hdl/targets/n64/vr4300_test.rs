//! Drives the crate generated from `vr4300.machine`'s isa (`machine build --isa VR4300`): Dillon's
//! N64 tests (`media/cache/n64-tests-roms`, the release's "simpleboot" ROMs, or `N64_TEST_ROMS`; the
//! tests skip without them). Each tests one instruction over many cases and leaves its verdict in
//! r30: -1 when all passed, else the number of the case that failed.
//!
//! As the suite says a young emulator may: no boot code is run. The megabyte after the ROM's first
//! 1000h is put at 1000h in memory, and the processor starts at the address the header gives.
use machine_v_r4300::{Bus, VR4300};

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

/// The ROM run until r30 says how it went (or so many instructions): r30, and the instructions made.
fn verdict(rom: &[u8], most: u64) -> (u64, u64) {
    let mut m = <VR4300>::new();
    for (i, b) in rom[0x1000..].iter().take(0x100000).enumerate() {
        m.bus.mem_write(0x1000 + i as u64, 8, *b as u128);
    }
    m.r.PC = ((u32::from_be_bytes([rom[8], rom[9], rom[10], rom[11]]) as i32) as i64) as u64;
    let mut made = 0;
    let word = |m: &mut VR4300, a: u64| (0..4).fold(0u32, |w, i| (w << 8) | m.bus.mem_read(a + i, 8) as u32);
    while made < most && m.r.R[30] == 0 {
        if m.step().is_err() {
            break;
        }
        made += 1;
        // (The tests fetch their cases from the cartridge by the peripheral interface's DMA. There
        // is no board yet: its registers are plain memory here, and a length written to the
        // "cartridge to memory" one (0460000Ch) is acted on at once: so many bytes, and one, from
        // the cartridge's address (04600004h, from 10000000h) to memory's (04600000h).)
        let len = word(&mut m, 0x0460_000C);
        if len != 0 {
            let (to, from) = (word(&mut m, 0x0460_0000) as u64 & 0xFF_FFFF, (word(&mut m, 0x0460_0004) & 0x0FFF_FFFF) as usize);
            for i in 0..=(len as usize & 0xFF_FFFF) {
                m.bus.mem_write(to + i as u64, 8, rom.get(from + i).copied().unwrap_or(0) as u128);
            }
            for i in 0..4 {
                m.bus.mem_write(0x0460_000C + i, 8, 0);
            }
        }
    }
    (m.r.R[30], made)
}

#[test]
fn dillon() {
    let Some(dir) = roms() else { return eprintln!("no ROMs; skipping") };
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "z64")).collect();
    names.sort();
    let mut failed = Vec::new();
    for p in &names {
        let (r30, made) = verdict(&std::fs::read(p).unwrap(), 50_000_000);
        let name = p.file_stem().unwrap().to_string_lossy().replace("_simpleboot", "");
        match r30 {
            u64::MAX => println!("{name}: passed ({made} instructions)"),
            0 => failed.push(format!("{name}: no verdict after {made} instructions")),
            n => failed.push(format!("{name}: case {n} failed")),
        }
    }
    assert!(failed.is_empty(), "failed: {failed:#?}");
}
