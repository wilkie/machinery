//! The NES (`nes.machine`'s `Nes`) as a WebAssembly module, with the 386
//! AT module's exports (`targets/i386/at386_wasm.rs`) so that the same
//! page drives it (`bench/wasm/page`): the cartridge, an iNES file, comes
//! where that machine's diskette does, and keys by their set-1 codes.
//!
//! The arrows are the pad; Z is B, X is A, Enter is Start, either Shift
//! or Backspace is Select.

use machine_nes::system::System;

/// A machine with an iNES file's cartridge in it, at its reset vector.
pub fn machine(file: &[u8]) -> System {
    let mut sys = System::new();
    if file.len() < 16 || &file[..4] != b"NES\x1a" { return sys; }
    let (prg_n, chr_n) = (file[4] as usize * 0x4000, file[5] as usize * 0x2000);
    let start = 16 + if file[6] & 4 != 0 { 512 } else { 0 };
    if file.len() < start + prg_n + chr_n || prg_n == 0 || prg_n > 0x100000 || chr_n > 0x100000 { return sys; }
    {
        let c = &mut sys.board().cart;
        c.prg[..prg_n].copy_from_slice(&file[start..start + prg_n]);
        c.chr[..chr_n].copy_from_slice(&file[start + prg_n..start + prg_n + chr_n]);
        c.mapper = (file[6] >> 4) | (file[7] & 0xF0);
        c.prg_size = prg_n.next_power_of_two() as u32;
        c.chr_size = if chr_n == 0 { 0x2000 } else { chr_n.next_power_of_two() as u32 };
        c.chr_ram = chr_n == 0;
        c.mirror = file[6] & 1;
    }
    sys.reset();
    let c = &sys.board().cart;
    let at = |a: usize| c.prg[(a & 0x7FFF) & (c.prg_size as usize - 1)] as u16;
    let vector = at(0xFFFC) | (at(0xFFFD) << 8);
    let r = &mut sys.cpu.r;
    r.PC = vector;
    r.S = 0xFD;
    r.P = 0x24;
    sys
}

/// So much emulated time more (at most so many instructions), stopping
/// when a frame is finished. The instructions made.
pub fn run_ms(sys: &mut System, ms: f64, steps: u64) -> u64 {
    let until = sys.seconds() + ms / 1000.0;
    let frames = sys.board().ppu.frames;
    let mut made = 0;
    while made < steps && sys.seconds() < until && sys.board().ppu.frames == frames {
        made += sys.run_until((steps - made).min(2000), |_| false).unwrap_or(0).max(1);
    }
    made
}

/// The chip's 64 colours as the page's dots (red, green and blue, 0 to
/// 63, in bits 16, 8 and 0): a common tabulation of the 2C02's.
pub const COLOURS: [u32; 64] = {
    const RGB: [u32; 64] = [
        0x545454, 0x001E74, 0x081090, 0x300088, 0x440064, 0x5C0030, 0x540400, 0x3C1800, 0x202A00, 0x083A00, 0x004000, 0x003C00, 0x00323C, 0, 0, 0,
        0x989698, 0x084CC4, 0x3032EC, 0x5C1EE4, 0x8814B0, 0xA01464, 0x982220, 0x783C00, 0x545A00, 0x287200, 0x087C00, 0x007628, 0x006678, 0, 0, 0,
        0xECEEEC, 0x4C9AEC, 0x787CEC, 0xB062EC, 0xE454EC, 0xEC58B4, 0xEC6A64, 0xD48820, 0xA0AA00, 0x74C400, 0x4CD020, 0x38CC6C, 0x38B4CC, 0x3C3C3C, 0, 0,
        0xECEEEC, 0xA8CCEC, 0xBCBCEC, 0xD4B2EC, 0xECAEEC, 0xECAED4, 0xECB4B0, 0xE4C490, 0xCCD278, 0xB4DE78, 0xA8E290, 0x98E2B4, 0xA0D6E4, 0xA0A2A0, 0, 0,
    ];
    let mut out = [0u32; 64];
    let mut i = 0;
    while i < 64 {
        let c = RGB[i];
        out[i] = (((c >> 16) & 0xFF) >> 2) << 16 | (((c >> 8) & 0xFF) >> 2) << 8 | ((c & 0xFF) >> 2);
        i += 1;
    }
    out
};

#[cfg(target_arch = "wasm32")]
mod exports {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static SYS: RefCell<Option<System>> = const { RefCell::new(None) };
        static DOTS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        static EXTENDED: RefCell<bool> = const { RefCell::new(false) };
        static AUDIO: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
        static AUDIO_AT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    #[no_mangle]
    pub extern "C" fn at_alloc(len: usize) -> *mut u8 {
        let mut v = vec![0u8; len];
        let p = v.as_mut_ptr();
        std::mem::forget(v);
        p
    }

    /// (The cartridge is the third: the 386 AT's diskette.)
    #[no_mangle]
    pub extern "C" fn at_new(_bios: *const u8, _bios_len: usize, _vga: *const u8, _vga_len: usize, rom: *const u8, rom_len: usize, _hd: *const u8, _hd_len: usize) {
        // SAFETY: the host filled this with `at_alloc`'s bytes.
        let rom = if rom_len == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(rom, rom_len) } };
        SYS.with(|c| *c.borrow_mut() = Some(machine(rom)));
    }

    #[no_mangle]
    pub extern "C" fn at_run_ms(ms: f64, steps: u64) -> u64 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| run_ms(s, ms, steps)))
    }

    #[no_mangle]
    pub extern "C" fn at_seconds() -> f64 {
        SYS.with(|c| c.borrow().as_ref().map_or(0.0, |s| s.seconds()))
    }

    /// A key's set-1 code (bit 7: released; E0h before an arrow's).
    #[no_mangle]
    pub extern "C" fn at_key(code: u32) {
        let code = code as u8;
        if code == 0xE0 {
            EXTENDED.with(|e| *e.borrow_mut() = true);
            return;
        }
        let extended = EXTENDED.with(|e| e.replace(false));
        // (A, B, Select, Start, up, down, left, right.)
        let bit: u8 = match (extended, code & 0x7F) {
            (false, 0x2D) => 0x01,
            (false, 0x2C) => 0x02,
            (false, 0x2A) | (false, 0x36) | (false, 0x0E) => 0x04,
            (false, 0x1C) => 0x08,
            (true, 0x48) => 0x10,
            (true, 0x50) => 0x20,
            (true, 0x4B) => 0x40,
            (true, 0x4D) => 0x80,
            _ => 0,
        };
        SYS.with(|c| {
            if let Some(s) = c.borrow_mut().as_mut() {
                let k = &mut s.board().io.pad1;
                *k = if code & 0x80 != 0 { *k & !bit } else { *k | bit };
            }
        });
    }

    /// The sound made since last asked: one channel, as floats from 0 to
    /// 1 (the chip's level; the host takes the steady part off), 44,744 a
    /// second. How many; then where.
    #[no_mangle]
    pub extern "C" fn at_audio_take() -> u32 {
        SYS.with(|c| {
            AUDIO.with(|a| {
                let mut a = a.borrow_mut();
                a.clear();
                if let Some(s) = c.borrow_mut().as_mut() {
                    let io = &s.board().io;
                    let now = io.played;
                    let n = now.wrapping_sub(AUDIO_AT.with(|x| x.get())).min(0x8000);
                    for i in 0..n {
                        a.push(io.pcm[(now.wrapping_sub(n).wrapping_add(i) & 0xFFFF) as usize] as f32 / 32768.0);
                    }
                    AUDIO_AT.with(|x| x.set(now));
                }
                a.len() as u32
            })
        })
    }
    #[no_mangle]
    pub extern "C" fn at_audio() -> *const f32 {
        AUDIO.with(|a| a.borrow().as_ptr())
    }
    #[no_mangle]
    pub extern "C" fn at_audio_rate() -> f64 {
        // (A sample every forty processor cycles: the PAL machine's are longer.)
        if option_env!("NES_PAL").is_some() { 26_601_712.0 / 16.0 / 40.0 } else { 21_477_272.0 / 12.0 / 40.0 }
    }
    #[no_mangle]
    pub extern "C" fn at_audio_channels() -> u32 { 1 }

    #[no_mangle]
    pub extern "C" fn at_listen(_on: u32) {}
    #[no_mangle]
    pub extern "C" fn at_draw(_every: u32) {}

    /// The picture as the page takes the 386 AT's: a `u32` a dot, 720 to
    /// a line.
    #[no_mangle]
    pub extern "C" fn at_frame() -> *const u32 {
        SYS.with(|c| {
            DOTS.with(|d| {
                let mut d = d.borrow_mut();
                d.resize(720 * 240, 0);
                if let Some(s) = c.borrow_mut().as_mut() {
                    let f = &s.board().ppu.frame;
                    for y in 0..240 {
                        for x in 0..256 {
                            d[y * 720 + x] = COLOURS[(f[y * 256 + x] & 63) as usize];
                        }
                    }
                }
                d.as_ptr()
            })
        })
    }
    #[no_mangle]
    pub extern "C" fn at_frame_width() -> u32 { 256 }
    #[no_mangle]
    pub extern "C" fn at_frame_height() -> u32 { 240 }
    #[no_mangle]
    pub extern "C" fn at_frames() -> u32 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| s.board().ppu.frames))
    }
}
