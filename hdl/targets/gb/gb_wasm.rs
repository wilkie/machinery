//! The Game Boy (`gb.machine`'s `GameBoy`) as a WebAssembly module, with
//! the 386 AT module's exports (`targets/i386/at386_wasm.rs`) so that the
//! same page drives it (`bench/wasm/page`): the cartridge's ROM comes
//! where that machine's diskette does, and keys by their set-1 codes.
//!
//! The arrows are the pad; Z is B, X is A, Enter is Start, either Shift
//! or Backspace is Select.

use machine_game_boy::system::System;

/// The machine as its boot ROM leaves it, with `rom` in the cartridge.
pub fn machine(rom: &[u8]) -> System {
    let mut sys = System::new();
    let n = rom.len().min(0x800000);
    sys.board().cart.rom[..n].copy_from_slice(&rom[..n]);
    sys.reset();
    let r = &mut sys.cpu.r;
    r.AF = 0x01B0; r.BC = 0x0013; r.DE = 0x00D8; r.HL = 0x014D; r.SP = 0xFFFE; r.PC = 0x0100;
    let b = sys.board();
    b.lcd.lcdc = 0x91;
    b.lcd.bgp = 0xFC;
    b.timer.div = 0xABCC;
    sys
}

/// So much emulated time more (at most so many instructions), stopping
/// when a frame is finished. The instructions made.
pub fn run_ms(sys: &mut System, ms: f64, steps: u64) -> u64 {
    let until = sys.seconds() + ms / 1000.0;
    let frames = sys.board().lcd.frames;
    let mut made = 0;
    while made < steps && sys.seconds() < until && sys.board().lcd.frames == frames {
        made += sys.run_until((steps - made).min(2000), |_| false).unwrap_or(0).max(1);
    }
    made
}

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

    /// (The ROM is the third: the 386 AT's diskette.)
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
        let bit: u8 = match (extended, code & 0x7F) {
            (true, 0x4D) => 0x01,
            (true, 0x4B) => 0x02,
            (true, 0x48) => 0x04,
            (true, 0x50) => 0x08,
            (false, 0x2D) => 0x10,
            (false, 0x2C) => 0x20,
            (false, 0x2A) | (false, 0x36) | (false, 0x0E) => 0x40,
            (false, 0x1C) => 0x80,
            _ => 0,
        };
        SYS.with(|c| {
            if let Some(s) = c.borrow_mut().as_mut() {
                let k = &mut s.board().joypad.keys;
                *k = if code & 0x80 != 0 { *k & !bit } else { *k | bit };
            }
        });
    }

    /// The sound made since last asked: pairs, left and right, as floats
    /// from -1 to 1 (65,536 pairs a second). How many pairs; then where.
    #[no_mangle]
    pub extern "C" fn at_audio_take() -> u32 {
        SYS.with(|c| {
            AUDIO.with(|a| {
                let mut a = a.borrow_mut();
                a.clear();
                if let Some(s) = c.borrow_mut().as_mut() {
                    let apu = &s.board().apu;
                    let now = apu.played;
                    let n = now.wrapping_sub(AUDIO_AT.with(|x| x.get())).min(0x7000);
                    for i in 0..n {
                        let k = (now.wrapping_sub(n).wrapping_add(i) << 1) & 0xFFFF;
                        a.push(apu.pcm[k as usize] as i16 as f32 / 32768.0);
                        a.push(apu.pcm[(k + 1) as usize] as i16 as f32 / 32768.0);
                    }
                    AUDIO_AT.with(|x| x.set(now));
                }
                (a.len() / 2) as u32
            })
        })
    }
    #[no_mangle]
    pub extern "C" fn at_audio() -> *const f32 {
        AUDIO.with(|a| a.borrow().as_ptr())
    }
    #[no_mangle]
    pub extern "C" fn at_audio_rate() -> f64 { 65536.0 }
    #[no_mangle]
    pub extern "C" fn at_audio_channels() -> u32 { 2 }

    #[no_mangle]
    pub extern "C" fn at_listen(_on: u32) {}
    #[no_mangle]
    pub extern "C" fn at_draw(_every: u32) {}

    /// The picture as the page takes the 386 AT's: a `u32` a dot (red,
    /// green and blue, 0 to 63, in bits 16, 8 and 0), 720 to a line.
    #[no_mangle]
    pub extern "C" fn at_frame() -> *const u32 {
        // (The four shades, as the screen's greens.)
        const SHADE: [u32; 4] = [0x383f34, 0x22301e, 0x121f17, 0x040a08];
        SYS.with(|c| {
            DOTS.with(|d| {
                let mut d = d.borrow_mut();
                d.resize(720 * 144, 0);
                if let Some(s) = c.borrow_mut().as_mut() {
                    let f = &s.board().lcd.frame;
                    for y in 0..144 {
                        for x in 0..160 {
                            d[y * 720 + x] = SHADE[(f[y * 160 + x] & 3) as usize];
                        }
                    }
                }
                d.as_ptr()
            })
        })
    }
    #[no_mangle]
    pub extern "C" fn at_frame_width() -> u32 { 160 }
    #[no_mangle]
    pub extern "C" fn at_frame_height() -> u32 { 144 }
    #[no_mangle]
    pub extern "C" fn at_frames() -> u32 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| s.board().lcd.frames))
    }
}
