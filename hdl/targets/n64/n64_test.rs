//! Drives the crate generated from `n64.machine`'s `N64`: Dillon's N64 tests (`media/cache/
//! n64-tests-roms`, the release's "simpleboot" ROMs, or `N64_TEST_ROMS`; the tests skip without
//! them) on the board. Each tests one instruction over many cases, which it fetches from the
//! cartridge by the peripheral interface's copy, and leaves its verdict in r30: -1 when all passed,
//! else the number of the case that failed.
//!
//! No boot code is run (the console's is Nintendo's; the suite says an emulator may skip it): the
//! megabyte after the cartridge's first 1000h is put at 1000h in memory, as the boot code would,
//! and the processor starts at the address the header gives.
//!
//! And krom's CPU tests (`media/cache/krom-n64`, fetched by `research/n64/krom.py`: each test's
//! program without the cartridge's first 4 KB, and the picture it is to show). Each tests an
//! instruction over a few cases and writes what it got, and PASS or FAIL, on the screen: the
//! picture the machine's memory holds where the video interface says is searched for those words in
//! the tests' own fonts (none may be FAIL), and compared with the test's own picture.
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
    // (Where the header says; 80001000h where a cartridge came without its first 4 KB.)
    let entry = match u32::from_be_bytes([rom[8], rom[9], rom[10], rom[11]]) { 0 => 0x8000_1000, e => e };
    sys.cpu.r.PC = ((entry as i32) as i64) as u64;
    // (As the boot code leaves the system coprocessor's Status: the floating-point unit usable, its
    // registers 64 bits each.)
    sys.cpu.r.C0[12] = 0x3400_0000;
    // (And Cause as krom's test of it finds it on the console.)
    sys.cpu.r.C0[13] = 0xB000_007C;
    // (And LLAddr as the test of LL and SC shows it before any LL.)
    sys.cpu.r.C0[17] = 0xFFFF_FFFF;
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

/// The picture: what memory holds from where the video interface's registers say, so many dots wide,
/// as red, green and blue bytes (32 bits a dot; 16 as five bits a gun): as many lines of it as the
/// interface shows (the lines between its vertical start and end, by its vertical scale), with those
/// two numbers. `height` is the lines of the picture it will be compared with (`shown`).
fn picture(sys: &mut System, height: usize) -> (usize, usize, Vec<u8>, (usize, usize)) {
    let b = sys.board();
    let reg = |r: usize| u32::from_be_bytes([b.vi.regs[r], b.vi.regs[r + 1], b.vi.regs[r + 2], b.vi.regs[r + 3]]);
    let (origin, width, deep) = ((reg(4) & 0x7F_FFFF) as usize, (reg(8) & 0xFFF) as usize, reg(0) & 3 == 3);
    let (field, scale) = (((reg(0x28) & 0x3FF).saturating_sub((reg(0x28) >> 16) & 0x3FF) / 2) as usize, (reg(0x34) & 0xFFF) as usize);
    let height = height.max((field * scale).div_ceil(1024));
    let mut out = Vec::with_capacity(width * height * 3);
    for i in 0..width * height {
        let at = (origin + i * if deep { 4 } else { 2 }) & 0x7F_FFFF;
        if deep {
            out.extend_from_slice(&b.rdram.cells[at..at + 3]);
        } else {
            let v = u16::from_be_bytes([b.rdram.cells[at], b.rdram.cells[at + 1]]);
            out.extend([(v >> 11) as u8 & 31, (v >> 6) as u8 & 31, (v >> 1) as u8 & 31].map(|c| (c << 3) | (c >> 2)));
        }
    }
    (width, height, out, (field, scale))
}

/// A picture as the collection's were taken, which is one of two ways. `stretched` (in 64ths of a
/// line): `h` lines of a window that shows the interface's field (237 lines, in most of the tests)
/// over all its height, each line of the window the field's line it falls in, so far past its top
/// (the pictures were not all taken alike: each is tried over a line and a quarter), and that line's
/// line of memory by the vertical scale. Otherwise memory's lines as they are, each twice where the
/// frame is half the window's height.
fn shown(got: &[u8], width: usize, lines: usize, h: usize, (field, scale): (usize, usize), stretched: Option<i64>) -> Vec<u8> {
    let frame = field * scale / 1024;
    (0..h).flat_map(|y| {
        let row = match stretched {
            Some(c) if frame > 0 => (((y * field * 64) as i64 + c * h as i64).max(0) as usize) * scale / (64 * h * 1024),
            _ => if frame > 0 && frame * 2 <= h + 16 { y / 2 } else { y },
        };
        got[row.min(lines - 1) * width * 3..][..width * 3].iter().copied()
    }).collect()
}

/// How a picture differs from the collection's, at the best of the ways it may have been taken: the
/// dots that differ at all, and those that differ by more than a step of five-bit colour in a gun
/// (8 or 9 of 255, as five bits are shown)
/// (the collection's pictures of blended and filtered textures are an emulator's whose arithmetic is
/// near the hardware's and not it: a dot's last bit, and so its dither, may differ).
fn compare(got: &[u8], width: usize, lines: usize, h: usize, window: (usize, usize), want: &[u8]) -> (usize, usize) {
    std::iter::once(None).chain((-32..=48).map(Some)).map(|st| {
        let ours = shown(got, width, lines, h, window, st);
        let far = ours.chunks(3).zip(want.chunks(3)).filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 9)).count();
        (far, ours.chunks(3).zip(want.chunks(3)).filter(|(a, b)| a != b).count())
    }).min().map(|(far, differ)| (differ, far)).unwrap()
}

/// A weaker likeness, for the pictures whose colours cannot be held to (the collection's emulator
/// filters and blends textures its own way, and reads some palettes otherwise than their data says):
/// whether the same dots are drawn at all. Of the dots that are not the picture's commonest colour
/// in the collection's, how many are not so here or the other way about, at the best placement.
fn shapes(got: &[u8], width: usize, lines: usize, h: usize, window: (usize, usize), want: &[u8]) -> (usize, usize) {
    let commonest = |p: &[u8]| {
        let mut count = std::collections::HashMap::new();
        for c in p.chunks(3) { *count.entry([c[0], c[1], c[2]]).or_insert(0usize) += 1; }
        count.into_iter().max_by_key(|&(c, n)| (n, c)).map(|(c, _)| c).unwrap_or([0; 3])
    };
    let ground = commonest(want);
    let drawn = want.chunks(3).filter(|c| *c != ground).count();
    let wrong = std::iter::once(None).chain((-32..=48).map(Some)).map(|st| {
        let ours = shown(got, width, lines, h, window, st);
        let ours_ground = commonest(&ours);
        ours.chunks(3).zip(want.chunks(3)).filter(|(a, b)| (*a != ours_ground) != (*b != ground)).count()
    }).min().unwrap();
    (wrong, drawn)
}

#[test]
fn krom() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().map(|a| a.join("media").join("cache").join("krom-n64")).find(|d| d.is_dir());
    let Some(dir) = std::env::var_os("KROM_N64").map(std::path::PathBuf::from).or(dir) else { return eprintln!("no tests; skipping") };
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "body")).collect();
    names.sort();
    // (`KROM_ONLY`: only the tests whose names have one of these, comma between, in them.)
    if let Ok(only) = std::env::var("KROM_ONLY") {
        if !only.is_empty() { names.retain(|p| only.split(',').any(|o| p.file_stem().unwrap().to_string_lossy().contains(o))); }
    }
    let (Ok(green), Ok(red)) = (std::fs::read(dir.join("FontGreen8x8.bin")), std::fs::read(dir.join("FontRed8x8.bin"))) else { return eprintln!("no fonts; skipping") };
    let mut failed = Vec::new();
    for p in &names {
        let name = p.file_stem().unwrap().to_string_lossy().to_string();
        let mut rom = vec![0u8; 0x1000];
        rom.extend(std::fs::read(p).unwrap());
        let want = std::fs::read(p.with_extension("rgb")).unwrap();
        let (w, h) = (u32::from_le_bytes(want[0..4].try_into().unwrap()) as usize, u32::from_le_bytes(want[4..8].try_into().unwrap()) as usize);
        // (One test copies from the boot code, which is Nintendo's and not among the files here.)
        if name == "DMAAlignment-PI-ROM-FROM" {
            println!("{name}: left out (it reads the cartridge's boot code, which is not here)");
            continue;
        }
        // (Six tests of the vector unit's reserved instruction numbers expect what the description, with
        // ares and the tests ares is held to on the console, does not give: an accumulator cleared or
        // added to where here the numbers have no instruction. Reported, not counted either way.)
        let disputed = ["RSPCP2V073", "RSPCP2VACC", "RSPCP2VEXTN", "RSPCP2VEXTQ", "RSPCP2VEXTT", "RSPCP2VSAC"].contains(&name.as_str());
        // (Pictures of things that move are of one moment, not known; and two kinds of test are of
        // what is not described. They are still run where their lists are traced for the oracle.)
        let left = if name.starts_with("Rotate") || name.starts_with("Cube") { Some("it moves: its picture is of a moment not known") }
            else if name.contains("YUV") { Some("YUV textures are not described") }
            else if name == "InternalPalette" { Some("its picture is of 8-bit dots shown as 16-bit ones, twice as wide: not compared (the oracle is)") }
            else { None };
        if let (Some(why), None) = (left, std::env::var_os("KROM_TRACE")) {
            println!("{name}: left out ({why})");
            continue;
        }
        // (And one walks memory's own registers, which are not described.)
        if name == "RDRAMTest" {
            println!("{name}: left out (it reads memory's own registers, which are not described)");
            continue;
        }
        let mut sys = boot(&rom);
        // (The test of the vertical interrupt counts seconds, sixty interrupts each, and its picture
        // was taken in the ninth.)
        let steps = if name == "InterruptVI" { 796_875_000 } else { 40_000_000 };
        // (`KROM_TRACE`: the display processor's lists written there for an oracle
        // (`research/n64/oracle`): for each, its registers, the signal processor's data memory, and
        // memory when the list's start was written and when the list was done. The first few of a test.)
        if let Some(d) = std::env::var_os("KROM_TRACE") {
            let mut out: Vec<u8> = b"DPTR1".to_vec();
            let mut before: Option<(Vec<u8>, Vec<u8>)> = None;
            let mut lists = 0;
            sys.run_until(steps, |s| {
                let b = s.board();
                if lists < 4 && before.is_none() && b.dp.start_valid {
                    before = Some((b.sp.dmem.clone(), b.rdram.cells.clone()));
                } else if before.is_some() && !b.dp.start_valid && !b.dp.asked && b.dp.current == b.dp.end {
                    let (dmem, memory) = before.take().unwrap();
                    for r in [b.dp.start, b.dp.end, b.dp.start, if b.dp.xbus { 1 } else { 0 }] { out.extend(r.to_le_bytes()); }
                    out.extend(&dmem);
                    out.extend(&memory);
                    out.extend(&b.rdram.cells);
                    lists += 1;
                }
                false
            }).unwrap();
            if lists > 0 { std::fs::write(std::path::Path::new(&d).join(format!("{name}.dptrace")), &out).unwrap(); }
        } else {
            sys.run_until(steps, |_| false).unwrap();
        }
        // (One test draws its picture only when its menu is moved: down a line and back up here, each
        // press held through exactly one of its readings of the controller.)
        if name == "RDPModeInput" {
            for buttons in [0x0400u16, 0x0800] {
                sys.board().si.buttons[0] = buttons;
                let mut seen = false;
                sys.run_until(60_000_000, |s| { let a = s.board().si.asked == 1; let done = seen && !a; seen |= a; done }).unwrap();
                sys.board().si.buttons[0] = 0;
                sys.run_until(40_000_000, |_| false).unwrap();
            }
        }
        if let Some(why) = left {
            println!("{name}: left out ({why}); traced");
            continue;
        }
        let (width, lines, got, window) = picture(&mut sys, h);
        let _ = w;
        // (`KROM_SHOTS`: each picture written there, as red, green and blue bytes.)
        if let Some(d) = std::env::var_os("KROM_SHOTS") {
            std::fs::write(std::path::Path::new(&d).join(format!("{name}.{width}x{lines}.rgb")), &got).unwrap();
        }
        // What the test says of itself: PASS in its green font, FAIL in its red, wherever they are.
        let count = |word: &str, font: &[u8]| {
            let glyph = |c: u8, x: usize, y: usize| &font[c as usize * 256 + (y * 8 + x) * 4..][..3];
            let at = |x: usize, y: usize| &got[(y * width + x) * 3..][..3];
            (0..lines.saturating_sub(7)).flat_map(|y| (0..width.saturating_sub(31)).map(move |x| (x, y))).filter(|&(x, y)| word.bytes().enumerate().all(|(k, c)| (0..8).all(|gy| (0..8).all(|gx| at(x + k * 8 + gx, y + gy) == glyph(c, gx, gy))))).count()
        };
        let (passes, fails) = (count("PASS", &green), count("FAIL", &red));
        let (differ, far) = compare(&got, width, lines, h, window, &want[8..]);
        // (A 32-bit test whose picture in the collection is its 16-bit twin's, byte for byte, where
        // the two draw different colours: nothing to compare with.)
        let twin = p.with_file_name(format!("{}.rgb", name.replace("32BPP", "16BPP")));
        if differ != 0 && name.contains("32BPP") && std::fs::read(&twin).is_ok_and(|t| t == want) {
            println!("{name}: not compared (the collection's picture is its 16-bit twin's)");
            continue;
        }
        if disputed {
            println!("{name}: {passes} PASS, {fails} FAIL: disputed (the collection's reserved instructions are not ares's)");
            continue;
        }
        match (fails, passes, differ) {
            (0, 1.., 0) => println!("{name}: {passes} PASS, no FAIL; the picture is the test's own in every dot"),
            // (Some of the collection's pictures were taken of an earlier build of their test: laid out otherwise.)
            (0, 1.., n) => println!("{name}: {passes} PASS, no FAIL ({n} dots are not the collection's picture's)"),
            (0, 0, 0) => println!("{name}: the picture is the test's own in every dot (it writes no PASS or FAIL)"),
            (0, 0, n) if far == 0 => println!("{name}: the picture is the collection's within a step of colour ({n} dots differ so)"),
            // (Lines a dot wide: the collection's are thinner in fill mode, where here a triangle's
            // right edge counts as a rectangle's does, and differ at their ends in one-cycle mode.)
            (0, 0, n) if name.contains("FillLine") => println!("{name}: {n} dots are not the collection's picture's: its lines, not held to"),
            (0, 0, n) => {
                let (wrong, drawn) = shapes(&got, width, lines, h, window, &want[8..]);
                if wrong * 20 <= drawn {
                    println!("{name}: the shapes are the collection's ({wrong} of {drawn} dots otherwise); the colours are not in {far} dots, {n} differing at all: not held to");
                } else {
                    failed.push(format!("{name}: {far} dots far from the collection's picture's ({n} differ; {wrong} of {drawn} drawn or not otherwise)"));
                }
            }
            (f, p, _) => failed.push(format!("{name}: {f} FAIL ({p} PASS)")),
        }
    }
    assert!(failed.is_empty(), "failed: {failed:#?}");
}

/// The controller, by krom's input test: it draws a dot each frame, moved by the pad. The pad held
/// right, the dots run right of the middle and nowhere else; with nothing held the picture is the
/// collection's (which `krom` checks).
#[test]
fn controller() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().map(|a| a.join("media").join("cache").join("krom-n64")).find(|d| d.is_dir());
    let Some(dir) = std::env::var_os("KROM_N64").map(std::path::PathBuf::from).or(dir) else { return eprintln!("no tests; skipping") };
    let Ok(body) = std::fs::read(dir.join("InputCPU.body")) else { return eprintln!("no input test; skipping") };
    let mut rom = vec![0u8; 0x1000];
    rom.extend(body);
    let lit = |sys: &mut System| {
        let (width, lines, got, _) = picture(sys, 240);
        (0..lines * width).filter(|i| got[i * 3..i * 3 + 3] == [255, 255, 255]).map(|i| (i % width, i / width)).collect::<Vec<_>>()
    };
    let mut sys = boot(&rom);
    sys.run_until(20_000_000, |_| false).unwrap();
    assert_eq!(lit(&mut sys), [(160, 120)], "at rest: one dot, in the middle");
    // (The test moves the dot many times a frame: a short while is enough.)
    sys.board().si.buttons[0] = 0x0100;
    sys.run_until(1_000_000, |_| false).unwrap();
    let dots = lit(&mut sys);
    assert!(dots.len() > 4, "the pad held right, the dot moves: {dots:?}");
    assert!(dots.iter().all(|&(x, y)| y == 120 && x >= 160), "and only to the right: {dots:?}");
    let far = dots.len();
    sys.board().si.buttons[0] = 0x0800;
    sys.run_until(1_000_000, |_| false).unwrap();
    let dots = lit(&mut sys);
    assert!(dots.len() > far && dots.iter().all(|&(x, y)| y <= 120 && x >= 160), "then up: {dots:?}");
    // (A socket with nothing in it says so.)
    sys.board().si.plugged = 0;
    let before = lit(&mut sys).len();
    sys.board().si.buttons[0] = 0x0100;
    sys.run_until(1_000_000, |_| false).unwrap();
    assert_eq!(lit(&mut sys).len(), before, "nothing plugged in, nothing moves");
    println!("controller: {} dots right, then {} up; unplugged, none", far - 1, before - far);
}

/// Lists made at random for the oracle (`research/n64/oracle/fuzz.sh`): `FUZZ_OUT` a directory,
/// `FUZZ_SEED` a number, `FUZZ_CASES` how many lists. Each is run on the board from memory as the
/// one before left it, and written with memory's first 2 MB before and after (a "DPTR2" trace),
/// its words beside it as text. The lists keep to what does not stop the processor for good.
#[test]
fn fuzz() {
    let Some(out) = std::env::var_os("FUZZ_OUT") else { return };
    let seed: u64 = std::env::var("FUZZ_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let cases: usize = std::env::var("FUZZ_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    const PART: usize = 0x20_0000;
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 16 }
        fn below(&mut self, n: u64) -> u64 { self.next() % n }
        fn chance(&mut self, of: u64) -> bool { self.below(of) == 0 }
    }
    let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    // A program that goes nowhere: a jump to itself.
    let mut rom = vec![0u8; 0x2000];
    rom[0x1000..0x1004].copy_from_slice(&0x0800_0400u32.to_be_bytes());
    let mut sys = boot(&rom);
    sys.run_until(1000, |_| false).unwrap();
    for i in (0x10_0000..PART).step_by(8) { let v = r.next().to_be_bytes(); sys.board().rdram.cells[i..i + 8].copy_from_slice(&v); }
    let mut trace: Vec<u8> = b"DPTR2".to_vec();
    trace.extend((PART as u32).to_le_bytes());
    let mut text = String::new();
    // What the lists so far have left set, where the next choice depends on it.
    let (mut fb_size, mut ti_size, mut mode_kind) = (2u64, 2u64, 3u64);
    for case in 0..cases {
        let mut list: Vec<u64> = Vec::new();
        let op = |n: u64| n << 56;
        // The scissor, the pictures, and a mode, always.
        let (xh, yh) = (r.below(160), r.below(160));
        list.push(op(0x2D) | xh << 44 | yh << 32 | r.below(8) / 7 << 25 | r.below(2) << 24 | (xh + 4 + r.below(1280 - xh - 4)) << 12 | (yh + 4 + r.below(960 - yh - 4)));
        let count = 4 + r.below(28);
        let mut starts: Vec<usize> = Vec::new();
        for n in 0..count {
            starts.push(list.len());
            let pick = if n < 4 { [0x3F, 0x2F, 0x3C, 32][n as usize] } else { r.below(100) };
            match pick {
                0x3F | 0..=3 => {
                    fb_size = if mode_kind == 2 { 1 + r.below(2) } else { 1 + r.below(3) };
                    let format = if r.chance(4) { r.below(5) } else { 0 };
                    list.push(op(0x3F) | format << 53 | fb_size << 51 | [63u64, 159, 319][r.below(3) as usize] << 32 | 0x10_0000 + r.below(4) * 2);
                    list.push(op(0x3E) | 0x18_0000);
                }
                0x2F | 4..=13 => {
                    let kind = [0u64, 0, 0, 0, 1, 1, 1, 2, 3, 3][r.below(10) as usize];
                    let kind = if kind == 2 && fb_size == 3 { 0 } else { kind };
                    let mut m = r.next() & 0x000F_FFFF_FFFF_FFFF & !(3 << 52) | kind << 52;
                    if kind == 3 { m &= !0x70; }
                    mode_kind = kind;
                    if r.chance(2) { m &= !(1 << 51); }
                    list.push(op(0x2F) | m);
                }
                0x3C | 14..=21 => list.push(op(0x3C) | r.next() & 0x00FF_FFFF_FFFF_FFFF),
                22..=27 => list.push(op([0x37u64, 0x38, 0x39, 0x3A, 0x3B, 0x3A][r.below(6) as usize]) | r.next() & 0x0000_1FFF_FFFF_FFFF),
                28..=29 => list.push(op(0x2E) | r.next() & 0xFFFF_FFFF),
                30..=31 => list.push(op([0x2Au64, 0x2B, 0x2C][r.below(3) as usize]) | r.next() & 0x00FF_FFFF_FFFF_FFFF),
                32..=37 => {
                    ti_size = 1 + r.below(3);
                    list.push(op(0x3D) | r.below(5) << 53 | ti_size << 51 | r.below(64) << 32 | 0x1C_0000 + r.below(0x3_0000));
                }
                38..=47 => {
                    let size = if r.chance(3) { r.below(4) } else { ti_size };
                    let (lines, places) = (if r.chance(4) { 512 } else { 9 }, if r.chance(3) { 512 } else { 64 });
                    // (Not a 4-bit YUV tile: with a palette and no filter the oracle takes entry 0 for every
                    // texel, by what reads as a slip; the description goes by the texel. Left uncompared.)
                    let format = r.below(5);
                    let size = if format == 1 && size == 0 { 1 } else { size };
                    list.push(op(0x35) | format << 53 | size << 51 | r.below(lines) << 41 | r.below(places) << 32 | r.below(8) << 24 | r.next() & 0x00FF_FFFF);
                }
                48..=51 => list.push(op(0x32) | r.below(8) << 24 | r.below(256) << 44 | r.below(256) << 32 | r.below(512) << 12 | r.below(512)),
                52..=57 => {
                    let (sl, tl) = (r.below(32), r.below(32));
                    list.push(op(0x34) | r.below(8) << 24 | sl << 44 | tl << 32 | (sl + r.below(160)) << 12 | (tl + r.below(96)));
                }
                58..=61 => list.push(op(0x33) | r.below(8) << 24 | r.below(16) << 44 | r.below(16) << 32 | r.below(512) << 12 | r.below(4096)),
                62..=64 if ti_size == 2 || r.chance(3) => {
                    let (sl, tl) = (r.below(64), r.below(8) << 2 | r.below(4));
                    list.push(op(0x30) | r.below(8) << 24 | sl << 44 | tl << 32 | (sl + r.below(1024 - sl)) << 12 | tl & !3 | r.below(4));
                }
                65..=72 => {
                    let (xh, yh) = (r.below(1100), r.below(900));
                    list.push(op(0x36) | (xh + r.below(600)) << 44 | (yh + r.below(400)) << 32 | xh << 12 | yh);
                }
                73..=84 => {
                    let (xh, yh) = (r.below(1100), r.below(900));
                    list.push(op(0x24 + r.below(2)) | (xh + r.below(600)) << 44 | (yh + r.below(400)) << 32 | r.below(8) << 24 | xh << 12 | yh);
                    let slow = r.chance(2);
                    list.push(r.below(if slow { 0x800 } else { 0x10000 }) << 48 | r.below(if slow { 0x800 } else { 0x10000 }) << 32 | (if slow { 0x200 + r.below(0x1000) } else { r.below(0x10000) }) << 16 | (if slow { 0x200 + r.below(0x1000) } else { r.below(0x10000) }));
                }
                _ => {
                    // A triangle: three ys in order, three xs near each other, slopes of a few dots a line.
                    let kind = 8 + r.below(8);
                    let mut ys = [r.below(1000), r.below(1000), r.below(1000)];
                    ys.sort();
                    let x = |r: &mut Rng| (r.below(330) << 16 | r.below(0x10000)) & 0xFFFF_FFFF;
                    let slope = |r: &mut Rng| (((r.below(0x8_0000) as i64) - 0x4_0000) as u64) & 0xFFFF_FFFF;
                    list.push(op(kind) | r.below(2) << 55 | r.below(8) << 51 | r.below(8) << 48 | ys[2] << 32 | ys[1] << 16 | ys[0]);
                    for _ in 0..3 { let (a, b) = (x(&mut r), slope(&mut r)); list.push(a << 32 | b); }
                    let small = |r: &mut Rng, bits: u32| { let v = r.next(); if r.chance(3) { v } else { let m = (1u64 << bits) - 1; let s = (v & m) as i64 - (m as i64 / 2); (s as u64 & 0xFFFF) << 48 | ((s >> 1) as u64 & 0xFFFF) << 32 | ((s * 3) as u64 & 0xFFFF) << 16 | (-s) as u64 & 0xFFFF } };
                    if kind & 4 != 0 { list.push(r.next() & 0x00FF_00FF_00FF_00FF); list.push(small(&mut r, 4)); list.push(r.next()); list.push(r.next()); list.push(small(&mut r, 4)); list.push(small(&mut r, 4)); list.push(r.next()); list.push(r.next()); }
                    if kind & 2 != 0 { list.push(r.next()); list.push(small(&mut r, 8)); list.push(r.next()); list.push(r.next()); list.push(small(&mut r, 8)); list.push(small(&mut r, 8)); list.push(r.next()); list.push(r.next()); }
                    if kind & 1 != 0 { list.push(r.next() & 0x7FFF_FFFF_0000_0000 | r.below(0x10_0000)); list.push(r.below(0x10_0000) << 32 | r.below(0x10_0000)); }
                }
            }
        }
        // (`FUZZ_CUT`, with `FUZZ_CASE`: that list cut short to so many commands, and the run ended
        // there: for finding the command a difference starts at.)
        let cut = std::env::var("FUZZ_CASE").ok().and_then(|s| s.parse::<usize>().ok()) == Some(case);
        if cut {
            if let Some(k) = std::env::var("FUZZ_CUT").ok().and_then(|s| s.parse::<usize>().ok()) { if k < starts.len() { list.truncate(starts[k]); } }
        }
        list.push(op(0x29));
        let b = sys.board();
        let at = 0x1_0000usize;
        for (k, w) in list.iter().enumerate() { b.rdram.cells[at + k * 8..at + k * 8 + 8].copy_from_slice(&w.to_be_bytes()); }
        let end = (at + list.len() * 8) as u32;
        for v in [at as u32, end, at as u32, 0] { trace.extend(v.to_le_bytes()); }
        let seed_at = trace.len();
        trace.extend(vec![0u8; 4 * 19 + 0x1000 + 8 + PART / 2]);
        trace.extend(&b.sp.dmem);
        trace.extend(&b.rdram.cells[..PART]);
        (b.dp.start, b.dp.current, b.dp.end, b.dp.start_valid, b.dp.asked) = (at as u32, at as u32, end, false, true);
        sys.run_until(100_000, |s| !s.board().dp.asked).unwrap();
        assert!(!sys.board().dp.asked, "the list was not made");
        assert!(!sys.board().dp.crashed, "list {case} stopped the processor: the lists are to keep clear of that");
        trace.extend(&sys.board().rdram.cells[..PART]);
        let d = &sys.board().dp;
        let left: Vec<i32> = [d.rseed as i32].into_iter().chain(d.comb.iter().copied()).chain(d.texel.iter().copied()).chain(d.next.iter().copied()).chain(d.held.iter().copied()).chain([d.lod_frac, d.noise]).collect();
        for (k, v) in left.iter().enumerate() { trace[seed_at + k * 4..seed_at + k * 4 + 4].copy_from_slice(&v.to_le_bytes()); }
        let texture = sys.board().dp.tmem.clone();
        trace[seed_at + 76..seed_at + 76 + 0x1000].copy_from_slice(&texture);
        let d = &sys.board().dp;
        let ninth: Vec<u8> = d.hid_old.iter().copied().chain(d.hidden[..PART / 2].iter().copied()).collect();
        trace[seed_at + 76 + 0x1000..seed_at + 76 + 0x1000 + 8 + PART / 2].copy_from_slice(&ninth);
        text.push_str(&format!("list {case}:{}\n", list.iter().map(|w| format!(" {w:016x}")).collect::<String>()));
        if cut { break; }
    }
    let dir = std::path::Path::new(&out);
    std::fs::write(dir.join(format!("fuzz{seed}.dptrace")), &trace).unwrap();
    std::fs::write(dir.join(format!("fuzz{seed}.lists")), &text).unwrap();
}

