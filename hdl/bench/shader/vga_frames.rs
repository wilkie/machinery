//! The VGA's display as a kernel, the Rust's side (`bench/shader/vga.sh`): the PC run to a few
//! screens, and at each what the kernel reads (its state's words and its memories, by the generated
//! `kernel_inputs.rs`), the frame the kernel gives made here by the Rust (`fn_scanline_at` for every
//! dot: what the reference makes), and the frame the machine drew a line at a time as the beam went
//! (`render`), written to SCENES/<name>.bin as 32-bit words: the width, the height, how many words
//! of state, how many memories, the state, each memory (its length, its words), the two frames.
use at386_run::{key, machine, run};
include!("kernel_inputs.rs");

fn media(name: &str) -> Vec<u8> {
    let dir = std::env::var("MEDIA").expect("MEDIA: the built media's directory");
    std::fs::read(std::path::Path::new(&dir).join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn scenes() {
    let out = std::env::var("SCENES").expect("SCENES: where to write");
    // (A scene: its disks, the instructions to run, the keys on the way.)
    let scenes: [(&str, &str, Option<&str>, u64, &[(u64, u8)]); 4] = [
        ("text", "lemm.img", None, 30_000_000, &[]),
        ("lemmings", "lemm.img", None, 400_000_000, &[]),
        ("jetpack", "jetpack.img", None, 900_000_000, &[]),
        ("fall", "omf.img", Some("omf_hd.img"), 600_000_000, &[(362_566_593, 0x1C), (440_906_607, 0x1C)]),
    ];
    for (name, disk, hd, steps, keys) in scenes {
        let hd = hd.map(media).unwrap_or_default();
        let mut sys = machine(&media("BIOS-bochs-legacy-at"), &media("VGABIOS-lgpl-latest"), &media(disk), &hd);
        // (Every frame drawn: the runner's machine draws none until asked.)
        sys.board().vga.draw_every = 1;
        // (And every line made by the kernel as the beam finishes it, beside the machine's own drawing.)
        sys.board().vga.kernel_lines = true;
        let mut made = 0u64;
        for (at, code) in keys.iter() {
            made += run(&mut sys, at - made);
            key(&mut sys, *code);
            made += run(&mut sys, 3_000_000);
            key(&mut sys, *code | 0x80);
        }
        run(&mut sys, steps - made);
        let words = sys.with_vga(|d, c| {
            let (w, h) = (720u32, d.frame_height.clamp(1, 480));
            let shown = d.frame_width.min(720);
            let state = kernel_state(d);
            let mems = kernel_mems(d);
            let mut v: Vec<u32> = vec![w, h, state.len() as u32, mems.len() as u32];
            v.extend(&state);
            for (_, m) in &mems {
                v.push(m.len() as u32);
                v.extend(m);
            }
            let t = std::time::Instant::now();
            for line in 0..h {
                for x in 0..w {
                    v.push(d.fn_scanline_at(c, line, x));
                }
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            for line in 0..h {
                for x in 0..w {
                    // (Past the width shown the machine draws nothing: what an
                    // earlier, wider mode left there is no part of the picture.)
                    v.push(if x < shown { d.frame[(line * 720 + x) as usize] } else { 0 });
                }
            }
            // The kernel made a line at a time, at each line's time, against the
            // machine's own drawing of the same lines at the same times.
            let apart = (0..h).flat_map(|line| (0..shown).map(move |x| (line * 720 + x) as usize)).filter(|i| d.kframe[*i] != d.frame[*i]).count();
            println!("SCENE {name}: the kernel's lines, each made as the beam finished it, differ from the machine's own drawing in {apart} dots of {} (the {shown} shown of each line)", shown * h);
            println!("SCENE {name}: {w} by {h}; the Rust makes the kernel's frame in {ms:.1} ms; mode: graphics {} 256-colour {} chars {}", d.attr[16] & 1, (d.dgc >> 6) & 1, d.t.shown_chars);
            v
        });
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        std::fs::write(std::path::Path::new(&out).join(format!("{name}.bin")), bytes).unwrap();
        // The lines by the host: the kernel's invocations kept (a log) while two frames go by, and
        // the machine's own drawing of the last of them, to compare with what a host makes of the log.
        // Written to <name>.log: the width shown, the height, the log's length, the log, the frame.
        at386_run::kernel_lines::host(&mut sys, true);
        for _ in 0..2 {
            let was = sys.board().vga.frames;
            while sys.board().vga.frames == was {
                run(&mut sys, 500);
            }
        }
        let mut log = Vec::new();
        at386_run::kernel_lines::take(&mut sys, &mut log);
        let v = &sys.board().vga;
        let (w, h) = (v.frame_width.min(720), v.frame_height.clamp(1, 480));
        println!("SCENE {name}: two frames' log: {} words", log.len() - 2);
        let mut words: Vec<u32> = vec![w, h, log.len() as u32 - 2];
        words.extend(&log[2..]);
        for line in 0..h {
            for x in 0..720 {
                words.push(if x < w { v.frame[(line * 720 + x) as usize] } else { 0 });
            }
        }
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        std::fs::write(std::path::Path::new(&out).join(format!("{name}.log")), bytes).unwrap();
    }
}
