//! What a device said of the read it last answered (`steady(mask, n)` in
//! its model, SPEC 8.3c): which of the value's bits stay as they are, and
//! until when. The JIT core asks, where a run that only waits goes round,
//! how long the wait may be skipped.
//!
//! A device says it only when asked: a wait asks (`ask`), the next read's
//! shim begins the read (`begin`: asked of this read, nothing said yet),
//! the device says (`asked`, `say`), and the wait takes what was said
//! (`take`).

use std::cell::Cell;

/// Asked of the next read; asked of this one; and from bit 4 up, how many
/// sayings this read has.
const ASK: u32 = 1;
const NOW: u32 = 2;

thread_local! {
    static S: Cell<u32> = const { Cell::new(0) };
    static SAID: [Cell<(u32, u64)>; 4] = const { [Cell::new((0, 0)), Cell::new((0, 0)), Cell::new((0, 0)), Cell::new((0, 0))] };
}

/// The next read is asked how long its value holds.
#[inline]
pub fn ask() {
    S.with(|s| s.set(s.get() | ASK));
}

/// A read begins: asked or not, and nothing said of it yet.
#[inline]
pub fn begin() {
    S.with(|s| {
        let v = s.get();
        if v != 0 {
            s.set(if v & ASK != 0 { NOW } else { 0 });
        }
    });
}

/// Whether the read being answered was asked.
#[inline]
pub fn asked() -> bool {
    S.with(|s| s.get() & NOW != 0)
}

/// The bits `mask` of the value being read hold until the time `until`.
#[inline]
pub fn say(mask: u32, until: u64) {
    S.with(|s| {
        let v = s.get();
        let i = (v >> 4) as usize;
        if i < 4 {
            SAID.with(|x| x[i].set((mask, until)));
            s.set(v + 16);
        }
    });
}

/// Until when all the bits `mask` of the value last read hold (0: not
/// said of them all); what was said is forgotten.
pub fn take(mask: u32) -> u64 {
    let n = S.with(|s| {
        let v = s.get();
        s.set(v & ASK);
        (v >> 4) as usize
    });
    let (mut covered, mut until) = (0u32, u64::MAX);
    SAID.with(|s| {
        for c in &s[..n.min(4)] {
            let (m, t) = c.get();
            if m & mask != 0 {
                covered |= m;
                until = until.min(t);
            }
        }
    });
    if covered & mask == mask && n > 0 && mask != 0 {
        until
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_soonest_of_the_bits_asked() {
        begin();
        assert!(!asked());
        assert_eq!(take(0xFF), 0);
        ask();
        begin();
        assert!(asked());
        say(0x01, 100);
        say(0x08, 5000);
        say(0xF6, u64::MAX);
        assert_eq!(take(0x08), 5000);
        // (Taken: said again; and asked once.)
        assert_eq!(take(0x08), 0);
        begin();
        assert!(!asked());
        say(0x01, 100);
        say(0x08, 5000);
        assert_eq!(take(0x09), 100);
        say(0x01, 100);
        // (Not all of them said.)
        assert_eq!(take(0x09), 0);
    }
}
