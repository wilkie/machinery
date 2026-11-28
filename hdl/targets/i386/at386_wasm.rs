//! The 386 AT run without a harness of the host's: built for `wasm32` it
//! is a module a host (Node, a page) drives through a few exports; built
//! natively it is a program that does the same and prints the same line,
//! to compare (`bench/wasm/build.sh`, `bench/wasm/run.mjs`).
//!
//! The host hands over the ROMs and the disks as bytes, asks for so many
//! instructions, and is told the instructions made, the time, and a
//! hash of the machine's saved state (`System::save_state`): two builds
//! that agree on it ran the same machine.

use machine_at386_vga::system::System;

/// The CMOS a configured AT has (as `at386_test.rs`).
fn cmos(disk_type: u8) -> [u8; 64] {
    let mut c = [0u8; 64];
    c[0..10].copy_from_slice(&[0x00, 0, 0x30, 0, 0x12, 0, 0x03, 0x02, 0x11, 0x26]);
    c[10] = 0x26;
    c[11] = 0x02;
    c[13] = 0x80;
    c[0x10] = 0x20;
    c[0x12] = disk_type << 4;
    c[0x14] = 0x01;
    c[0x15] = 0x80;
    c[0x16] = 0x02;
    c[0x17] = 0x00;
    c[0x18] = 0x0C;
    let sum: u16 = c[0x10..=0x2D].iter().map(|&b| b as u16).sum();
    c[0x2E] = (sum >> 8) as u8;
    c[0x2F] = sum as u8;
    c[0x32] = 0x20;
    // (The Bochs BIOS: the diskette, then the fixed disk; the extended
    // memory from 30h-31h.)
    c[0x3D] = 0x21;
    c[0x30] = c[0x17];
    c[0x31] = c[0x18];
    c
}

/// The AT with the free ROMs, a diskette in drive A and (not empty) a
/// fixed disk of type 2, after reset; not drawing.
pub fn machine(bios: &[u8], vga: &[u8], disk: &[u8], hd: &[u8]) -> System {
    let mut sys = System::new();
    sys.board().rom.cells = bios.to_vec();
    sys.board().vga.bios[..vga.len()].copy_from_slice(vga);
    sys.board().rtc.cmos.copy_from_slice(&cmos(if hd.is_empty() { 0 } else { 2 }));
    if !hd.is_empty() {
        let h = &mut sys.board().hdc;
        h.present = true;
        h.cylinders = 615;
        h.heads = 4;
        h.sectors = 17;
        h.image[..hd.len()].copy_from_slice(hd);
    }
    sys.reset();
    if !disk.is_empty() {
        let spt = u16::from_le_bytes([disk[24], disk[25]]) as u32;
        let heads = u16::from_le_bytes([disk[26], disk[27]]) as u32;
        let total = u16::from_le_bytes([disk[19], disk[20]]) as u32;
        let f = &mut sys.board().fdc;
        f.image[..disk.len()].copy_from_slice(disk);
        f.present = true;
        f.sectors = spt;
        f.heads = heads;
        f.cylinders = total / (spt * heads);
        f.rate = if spt >= 15 { 0 } else { 1 };
        f.changed = true;
    }
    sys.board().vga.draw_every = 0;
    sys
}

/// So much emulated time more, in milliseconds (at most `steps`
/// instructions), or until the VGA completes a frame if that is sooner
/// (the picture is drawn a line at a time as the beam goes: it is whole
/// only then): the instructions made.
pub fn run_ms(sys: &mut System, ms: f64, steps: u64) -> u64 {
    let until = sys.seconds() + ms / 1000.0;
    let frames = sys.board().vga.frames;
    let mut made = 0;
    while made < steps && sys.seconds() < until && sys.board().vga.frames == frames {
        match sys.run_until(steps - made, |s| s.seconds() >= until || s.board().vga.frames != frames) {
            Ok(0) | Err(_) => break,
            Ok(n) => made += n,
        }
    }
    made
}

/// A key's code to the keyboard (set 1: a make code, or with bit 7 a
/// break code; `E0` before an extended key's).
pub fn key(sys: &mut System, code: u8) {
    sys.with_kbc(|kb, ctx| kb.fn_key(ctx, code));
}

/// The machine goes on from a saved state (`System::save_state`: any
/// profile's), what an observer sees of it recorded from here
/// (`observed`), drawing every frame. False if the state does not load.
pub fn resume(sys: &mut System, state: &[u8]) -> bool {
    sys.observe(true);
    if sys.load_state(state).is_err() {
        return false;
    }
    sys.board().vga.draw_every = 1;
    true
}

/// FNV-1a of what the board's `observe` recorded of the run (the bytes
/// `machine conform` compares profiles by).
pub fn observed(sys: &mut System) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in sys.observe_run().bytes() {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// So many instructions more (fewer if the machine stops): those made.
pub fn run(sys: &mut System, steps: u64) -> u64 {
    let mut made = 0;
    while made < steps {
        match sys.run_until(steps - made, |_| false) {
            Ok(0) | Err(_) => break,
            Ok(n) => made += n,
        }
    }
    made
}

/// Where the processor is, to tell two builds apart: its registers, the
/// instruction it last made and the time.
pub fn place(sys: &mut System) -> String {
    let now = sys.now() as u64;
    let counts = counts(sys);
    let due = sys.board().marks.next_due;
    let c = &sys.cpu;
    let r = &c.r;
    let jit = bulk(c);
    format!(
        "{:04x}:{:08x} eax {:08x} ebx {:08x} ecx {:08x} edx {:08x} esi {:08x} edi {:08x} ebp {:08x} esp {:08x} eflags {:08x} ds {:04x} es {:04x} ss {:04x} now {now} due {due} {jit} {counts} last {:?}",
        r.CS.selector, r.EIP, r.EAX, r.EBX, r.ECX, r.EDX, r.ESI, r.EDI, r.EBP, r.ESP, r.EFLAGS, r.DS.selector, r.ES.selector, r.SS.selector, c.last
    )
}

/// The JIT core's notes of a repeated instruction's time (profiles with
/// that core and `repeat: bulk`).
#[cfg(feature = "bulk")]
fn bulk(c: &machine_at386_vga::I386<machine_at386_vga::system::Board>) -> String {
    format!("mark {} dt {}", c.jit_bulk_mark, c.jit_bulk_dt)
}
#[cfg(not(feature = "bulk"))]
fn bulk(_: &machine_at386_vga::I386<machine_at386_vga::system::Board>) -> String {
    String::new()
}

/// The dispatcher's counts (`System::trace_counts`): steps compiled code
/// made, its entries, steps made one at a time, steps replayed.
#[cfg(feature = "jit")]
fn counts(sys: &mut System) -> String {
    let c = sys.trace_counts();
    format!("compiled {} entries {} single {} replayed {}", c[8], c[9], c[10], c[11])
}
#[cfg(not(feature = "jit"))]
fn counts(_: &mut System) -> String {
    String::new()
}

/// What the display's kernel reads (`machine shader --kernel
/// Vga.scanline`, SPEC 12.4), for a host that has its graphics
/// processor make the picture: the frame's width and height in dots, how
/// many words of state and how many memories, the state's words, then
/// each memory (its length, its words).
#[cfg(feature = "kernel")]
pub mod kernel_inputs {
    include!("kernel_inputs.rs");
}

/// The display's kernel made by the host a line at a time (SPEC 12.4):
/// where the VGA invokes `scanline`, the invocation is kept, with the
/// blocks of memory written since the last, and the host makes the lines
/// later, in order, each with the memory of its moment.
#[cfg(feature = "kernel")]
pub mod kernel_lines {
    use super::System;
    use std::cell::RefCell;
    thread_local! {
        static LOG: RefCell<super::kernel_inputs::KernelLog> = RefCell::new(Default::default());
    }
    fn hook(dev: &mut machine_at386_vga::Vga, _kernel: u32, args: &[u32]) {
        LOG.with(|l| l.borrow_mut().invoke(dev, args));
    }
    /// The host makes the lines (or the machine does again). The log
    /// starts over: every block of memory goes into it anew.
    pub fn host(sys: &mut System, on: bool) {
        let v = &mut sys.board().vga;
        v.kernel_lines = on;
        v.kernel_hook = on.then_some(machine_at386_vga::VgaKernelHook(hook));
        LOG.with(|l| {
            let mut l = l.borrow_mut();
            l.forget();
            l.words.clear();
        });
    }
    /// The log since last taken, after the picture's width and height.
    pub fn take(sys: &mut System, out: &mut Vec<u32>) {
        out.clear();
        let (w, h) = super::shown(sys);
        out.extend([w, h]);
        LOG.with(|l| out.append(&mut l.borrow_mut().words));
    }
}

/// The picture's width and height in dots, as the registers give them.
#[cfg(feature = "kernel")]
fn shown(sys: &mut System) -> (u32, u32) {
    sys.with_vga(|d, c| ((d.t.shown_chars * d.fn_char_dots(c)).min(720), d.t.shown_lines.min(480)))
}
#[cfg(feature = "kernel")]
pub fn kernel(sys: &mut System, out: &mut Vec<u32>) {
    out.clear();
    sys.with_vga(|d, c| {
        let w = (d.t.shown_chars * d.fn_char_dots(c)).min(720);
        let h = d.t.shown_lines.min(480);
        let state = kernel_inputs::kernel_state(d);
        let mems = kernel_inputs::kernel_mems(d);
        out.extend([w, h, state.len() as u32, mems.len() as u32]);
        out.extend(&state);
        for (_, m) in &mems {
            out.push(m.len() as u32);
            out.extend(m);
        }
    });
}

/// The entries before a run is compiled (profiles with the JIT core; to
/// be said before the machine runs). False where it means nothing.
pub fn set_hot(entries: u32) -> bool {
    #[cfg(feature = "jit")]
    return machine_at386_vga::I386::<machine_at386_vga::system::Board>::jit_set_hot(entries);
    #[cfg(not(feature = "jit"))]
    {
        let _ = entries;
        false
    }
}

/// FNV-1a of the machine's saved state.
pub fn state_hash(sys: &mut System) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in sys.save_state() {
        h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The exports, for a host that holds the module's memory. One machine a
/// module. (`unsafe`: the host's bytes are in this module's memory at the
/// addresses it gives; this file is a harness, as a test is.)
#[cfg(target_arch = "wasm32")]
mod exports {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static SYS: RefCell<Option<System>> = const { RefCell::new(None) };
        static PLACE: RefCell<String> = const { RefCell::new(String::new()) };
        static STATE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static AUDIO: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
        #[cfg(feature = "kernel")]
        static KERNEL: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        static AUDIO_AT: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
    }

    /// So many bytes for the host to fill.
    #[no_mangle]
    pub extern "C" fn at_alloc(len: usize) -> *mut u8 {
        let mut v = vec![0u8; len];
        let p = v.as_mut_ptr();
        std::mem::forget(v);
        p
    }

    #[no_mangle]
    pub extern "C" fn at_new(bios: *const u8, bios_len: usize, vga: *const u8, vga_len: usize, disk: *const u8, disk_len: usize, hd: *const u8, hd_len: usize) {
        // SAFETY: the host filled these with `at_alloc`'s bytes.
        let s = |p: *const u8, n: usize| if n == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(p, n) } };
        let sys = machine(s(bios, bios_len), s(vga, vga_len), s(disk, disk_len), s(hd, hd_len));
        SYS.with(|c| *c.borrow_mut() = Some(sys));
    }

    #[no_mangle]
    pub extern "C" fn at_run_ms(ms: f64, steps: u64) -> u64 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| run_ms(s, ms, steps)))
    }

    #[no_mangle]
    pub extern "C" fn at_seconds() -> f64 {
        SYS.with(|c| c.borrow().as_ref().map_or(0.0, |s| s.seconds()))
    }

    #[no_mangle]
    pub extern "C" fn at_key(code: u32) {
        SYS.with(|c| {
            if let Some(s) = c.borrow_mut().as_mut() {
                key(s, code as u8);
            }
        });
    }

    /// Whether anyone hears the FM chip (a host that plays no sound says
    /// not: its samples are then not made).
    #[no_mangle]
    pub extern "C" fn at_listen(on: u32) {
        SYS.with(|c| {
            if let Some(s) = c.borrow_mut().as_mut() {
                s.board().opl.listen = on != 0;
            }
        });
    }

    /// The sound made since last asked: the FM chip's samples (it makes
    /// 49,716 a second) with the Sound Blaster's digitised ones laid
    /// along them, one channel, as floats from -1 to 1. How many; then
    /// where they are.
    #[no_mangle]
    pub extern "C" fn at_audio_take() -> u32 {
        SYS.with(|c| {
            AUDIO.with(|a| {
                let (mut a, mut at) = (a.borrow_mut(), AUDIO_AT.with(|x| x.get()));
                a.clear();
                if let Some(s) = c.borrow_mut().as_mut() {
                    // (Each chip brought up to the present first: left to
                    // itself it is advanced only when the program touches
                    // it or it has an interrupt to raise.)
                    let (fm_was, sb_was) = at;
                    let mut fm: Vec<f32> = Vec::new();
                    let fm_now = s.with_opl(|o, _| {
                        let n = o.played.wrapping_sub(fm_was).min(0x8000);
                        fm.extend((0..n).map(|i| o.pcm[(o.played.wrapping_sub(n).wrapping_add(i) & 0xFFFF) as usize] as i16 as f32 / 32768.0));
                        o.played
                    });
                    let mut sb: Vec<f32> = Vec::new();
                    let (sb_now, sb_last) = s.with_sb(|d, _| {
                        let m = d.played.wrapping_sub(sb_was).min(0x8000);
                        sb.extend((0..m).map(|i| (d.pcm[(d.played.wrapping_sub(m).wrapping_add(i) & 0xFFFF) as usize] as f32 - 128.0) / 128.0));
                        (d.played, if d.played == 0 { 0.0 } else { (d.pcm[(d.played.wrapping_sub(1) & 0xFFFF) as usize] as f32 - 128.0) / 128.0 })
                    });
                    let n = fm.len();
                    for (i, f) in fm.iter().enumerate() {
                        // (The digitised samples of this stretch, spread over it; none: the last one held.)
                        let d = if sb.is_empty() { sb_last } else { sb[i * sb.len() / n] };
                        a.push((f * 2.0 + d * 0.6).clamp(-1.0, 1.0));
                    }
                    at = (fm_now, sb_now);
                }
                AUDIO_AT.with(|x| x.set(at));
                a.len() as u32
            })
        })
    }
    #[no_mangle]
    pub extern "C" fn at_audio() -> *const f32 {
        AUDIO.with(|a| a.borrow().as_ptr())
    }
    #[no_mangle]
    pub extern "C" fn at_audio_rate() -> f64 { 14_318_180.0 / 288.0 }
    #[no_mangle]
    pub extern "C" fn at_audio_channels() -> u32 { 1 }

    /// The VGA draws one frame in so many (0: none).
    /// The display's kernel's inputs taken now (`kernel`): how many
    /// words; then where they are.
    #[cfg(feature = "kernel")]
    #[no_mangle]
    pub extern "C" fn at_kernel_take() -> u32 {
        SYS.with(|c| {
            KERNEL.with(|k| {
                let mut k = k.borrow_mut();
                if let Some(s) = c.borrow_mut().as_mut() {
                    kernel(s, &mut k);
                }
                k.len() as u32
            })
        })
    }
    /// The host makes the display's lines from the log of the kernel's
    /// invocations (`kernel_lines`), or no longer.
    #[cfg(feature = "kernel")]
    #[no_mangle]
    pub extern "C" fn at_kernel_lines(on: u32) {
        SYS.with(|c| {
            if let Some(s) = c.borrow_mut().as_mut() {
                kernel_lines::host(s, on != 0);
            }
        });
    }
    /// The log since last taken (`kernel_lines::take`): how many words;
    /// `at_kernel` says where.
    #[cfg(feature = "kernel")]
    #[no_mangle]
    pub extern "C" fn at_kernel_log_take() -> u32 {
        SYS.with(|c| {
            KERNEL.with(|k| {
                let mut k = k.borrow_mut();
                if let Some(s) = c.borrow_mut().as_mut() {
                    kernel_lines::take(s, &mut k);
                }
                k.len() as u32
            })
        })
    }
    #[cfg(feature = "kernel")]
    #[no_mangle]
    pub extern "C" fn at_kernel() -> *const u32 {
        KERNEL.with(|k| k.borrow().as_ptr())
    }

    #[no_mangle]
    pub extern "C" fn at_draw(every: u32) {
        SYS.with(|c| {
            if let Some(s) = c.borrow_mut().as_mut() {
                s.board().vga.draw_every = every;
            }
        });
    }

    /// The picture: the address of its dots (a `u32` each: red, green
    /// and blue, 0 to 63, in bits 16, 8 and 0; 720 a line), its width and
    /// height in dots, and the frames drawn so far.
    #[no_mangle]
    pub extern "C" fn at_frame() -> *const u32 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(std::ptr::null(), |s| s.board().vga.frame.as_ptr()))
    }

    #[no_mangle]
    pub extern "C" fn at_frame_width() -> u32 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| s.board().vga.frame_width))
    }

    #[no_mangle]
    pub extern "C" fn at_frame_height() -> u32 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| s.board().vga.frame_height))
    }

    #[no_mangle]
    pub extern "C" fn at_frames() -> u32 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| s.board().vga.frames))
    }

    #[no_mangle]
    pub extern "C" fn at_resume(state: *const u8, len: usize) -> u32 {
        // SAFETY: the host filled these with `at_alloc`'s bytes.
        let state = unsafe { std::slice::from_raw_parts(state, len) };
        SYS.with(|c| c.borrow_mut().as_mut().is_some_and(|s| resume(s, state))) as u32
    }

    /// The saved state, as bytes for the host: their address;
    /// `at_state_len` their length (of the last asked for).
    #[no_mangle]
    pub extern "C" fn at_state() -> *const u8 {
        let bytes = SYS.with(|c| c.borrow_mut().as_mut().map_or(Vec::new(), |s| s.save_state()));
        STATE.with(|p| {
            *p.borrow_mut() = bytes;
            p.borrow().as_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn at_state_len() -> usize {
        STATE.with(|p| p.borrow().len())
    }

    #[no_mangle]
    pub extern "C" fn at_observed() -> u64 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, observed))
    }

    #[no_mangle]
    pub extern "C" fn at_set_hot(entries: u32) -> u32 {
        set_hot(entries) as u32
    }

    #[no_mangle]
    pub extern "C" fn at_run(steps: u64) -> u64 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, |s| run(s, steps)))
    }

    #[no_mangle]
    pub extern "C" fn at_now() -> u64 {
        SYS.with(|c| c.borrow().as_ref().map_or(0, |s| s.now() as u64))
    }

    /// `place`, as bytes for the host: their address; `at_place_len`
    /// their length (of the last asked for).
    #[no_mangle]
    pub extern "C" fn at_place() -> *const u8 {
        let text = SYS.with(|c| c.borrow_mut().as_mut().map_or(String::new(), place));
        PLACE.with(|p| {
            *p.borrow_mut() = text;
            p.borrow().as_ptr()
        })
    }

    #[no_mangle]
    pub extern "C" fn at_place_len() -> usize {
        PLACE.with(|p| p.borrow().len())
    }

    #[no_mangle]
    pub extern "C" fn at_state_hash() -> u64 {
        SYS.with(|c| c.borrow_mut().as_mut().map_or(0, state_hash))
    }
}
