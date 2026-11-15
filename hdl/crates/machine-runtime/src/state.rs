//! Saved machine state (SPEC 12.2): what a system's description declares
//! (registers, a component's states and memories, the signals and the
//! time), written by the generated `System::save_state` and read by
//! `load_state` of any profile's build of the same system.
//!
//! A saved state is a list of named sections; a section is its fields'
//! values in the order they are declared, each by its type's fixed
//! encoding (little-endian numbers, a memory's length before its cells).
//! Nothing derived or cached is saved (a build rebuilds or forgets it).

/// A value saved field by field.
pub trait Save {
    fn save(&self, out: &mut Vec<u8>);
    /// Reads the value from the front of `inp`; false when it is not there.
    fn load(&mut self, inp: &mut &[u8]) -> bool;
}

macro_rules! int {
    ($($t:ty),*) => { $(
        impl Save for $t {
            #[inline]
            fn save(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            #[inline]
            fn load(&mut self, inp: &mut &[u8]) -> bool {
                const N: usize = std::mem::size_of::<$t>();
                let Some(b) = inp.get(..N) else { return false };
                *self = <$t>::from_le_bytes(b.try_into().unwrap());
                *inp = &inp[N..];
                true
            }
        }
    )* };
}
int!(u8, u16, u32, u64, u128, i8, i16, i32, i64, i128);

impl Save for bool {
    fn save(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn load(&mut self, inp: &mut &[u8]) -> bool {
        let Some(b) = inp.first() else { return false };
        *self = *b != 0;
        *inp = &inp[1..];
        true
    }
}

impl<T: Save, const N: usize> Save for [T; N] {
    fn save(&self, out: &mut Vec<u8>) {
        for v in self {
            v.save(out);
        }
    }
    fn load(&mut self, inp: &mut &[u8]) -> bool {
        self.iter_mut().all(|v| v.load(inp))
    }
}

/// A memory: its length, then its cells. Loaded into one of the same
/// length only.
impl<T: Save> Save for Vec<T> {
    fn save(&self, out: &mut Vec<u8>) {
        (self.len() as u64).save(out);
        for v in self {
            v.save(out);
        }
    }
    fn load(&mut self, inp: &mut &[u8]) -> bool {
        let mut n = 0u64;
        if !n.load(inp) || n as usize != self.len() {
            return false;
        }
        self.iter_mut().all(|v| v.load(inp))
    }
}

impl<A: Save, B: Save> Save for (A, B) {
    fn save(&self, out: &mut Vec<u8>) {
        self.0.save(out);
        self.1.save(out);
    }
    fn load(&mut self, inp: &mut &[u8]) -> bool {
        self.0.load(inp) && self.1.load(inp)
    }
}

impl<A: Save, B: Save, C: Save> Save for (A, B, C) {
    fn save(&self, out: &mut Vec<u8>) {
        self.0.save(out);
        self.1.save(out);
        self.2.save(out);
    }
    fn load(&mut self, inp: &mut &[u8]) -> bool {
        self.0.load(inp) && self.1.load(inp) && self.2.load(inp)
    }
}

/// How many cells a block of media is: what a saved state holds of a
/// `media` memory is the blocks written since the host filled it.
pub const MEDIA_BLOCK: usize = 512;

fn media_hash<T: Save>(cells: &[T], h: u64, scratch: &mut Vec<u8>) -> u64 {
    scratch.clear();
    for c in cells {
        c.save(scratch);
    }
    scratch.iter().fold(h, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

/// Notes a write to cell `i` of a media memory in its `dirty` bitmap.
#[inline]
pub fn media_wrote(dirty: &mut [u64], i: usize) {
    let b = i / MEDIA_BLOCK;
    dirty[b / 64] |= 1 << (b % 64);
}

/// A media memory's bitmap: a bit a block.
pub fn media_bitmap(len: usize) -> Vec<u64> {
    vec![0; len.div_ceil(MEDIA_BLOCK).div_ceil(64)]
}

/// Saves a media memory: its length, a hash of the blocks not written
/// (the host's), and each written block.
pub fn save_media<T: Save>(cells: &[T], dirty: &[u64], out: &mut Vec<u8>) {
    let blocks = cells.len().div_ceil(MEDIA_BLOCK);
    let is_dirty = |b: usize| dirty[b / 64] >> (b % 64) & 1 == 1;
    let mut scratch = Vec::new();
    let mut clean = 0xcbf29ce484222325u64;
    let mut written = Vec::new();
    let mut count = 0u64;
    for b in 0..blocks {
        let block = &cells[b * MEDIA_BLOCK..((b + 1) * MEDIA_BLOCK).min(cells.len())];
        if is_dirty(b) {
            (b as u64).save(&mut written);
            for c in block {
                c.save(&mut written);
            }
            count += 1;
        } else {
            clean = media_hash(block, clean, &mut scratch);
        }
    }
    (cells.len() as u64).save(out);
    clean.save(out);
    count.save(out);
    out.extend_from_slice(&written);
}

/// Loads a media memory over the host's: false when the saved one is of
/// another length, or the blocks it did not write are not the host's here
/// (other media).
pub fn load_media<T: Save>(cells: &mut [T], dirty: &mut [u64], inp: &mut &[u8]) -> bool {
    let (mut len, mut clean, mut count) = (0u64, 0u64, 0u64);
    if !(len.load(inp) && clean.load(inp) && count.load(inp)) || len as usize != cells.len() {
        return false;
    }
    dirty.iter_mut().for_each(|w| *w = 0);
    let blocks = cells.len().div_ceil(MEDIA_BLOCK);
    for _ in 0..count {
        let mut b = 0u64;
        if !b.load(inp) || b as usize >= blocks {
            return false;
        }
        let b = b as usize;
        let end = ((b + 1) * MEDIA_BLOCK).min(cells.len());
        if !cells[b * MEDIA_BLOCK..end].iter_mut().all(|c| c.load(inp)) {
            return false;
        }
        dirty[b / 64] |= 1 << (b % 64);
    }
    // What was not written is the host's: the same media.
    let mut scratch = Vec::new();
    let mut here = 0xcbf29ce484222325u64;
    for b in 0..blocks {
        if dirty[b / 64] >> (b % 64) & 1 == 0 {
            here = media_hash(&cells[b * MEDIA_BLOCK..((b + 1) * MEDIA_BLOCK).min(cells.len())], here, &mut scratch);
        }
    }
    here == clean
}

const MAGIC: &[u8] = b"MSTATE1\n";

/// A state being written: named sections.
#[derive(Default)]
pub struct Writer {
    out: Vec<u8>,
}

impl Writer {
    pub fn new() -> Writer {
        Writer { out: MAGIC.to_vec() }
    }

    /// A section: `fill` writes its fields.
    pub fn section(&mut self, name: &str, fill: impl FnOnce(&mut Vec<u8>)) {
        let mut body = Vec::new();
        fill(&mut body);
        (name.len() as u32).save(&mut self.out);
        self.out.extend_from_slice(name.as_bytes());
        (body.len() as u64).save(&mut self.out);
        self.out.extend_from_slice(&body);
    }

    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}

/// A saved state's sections, by name.
pub struct Reader<'a> {
    sections: Vec<(&'a str, &'a [u8])>,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Result<Reader<'a>, String> {
        let mut inp = data.strip_prefix(MAGIC).ok_or("not a saved machine state")?;
        let mut sections = Vec::new();
        while !inp.is_empty() {
            let (mut n, mut len) = (0u32, 0u64);
            if !n.load(&mut inp) || inp.len() < n as usize {
                return Err("a saved state cut short".into());
            }
            let name = std::str::from_utf8(&inp[..n as usize]).map_err(|_| "a saved state's section name")?;
            inp = &inp[n as usize..];
            if !len.load(&mut inp) || inp.len() < len as usize {
                return Err("a saved state cut short".into());
            }
            sections.push((name, &inp[..len as usize]));
            inp = &inp[len as usize..];
        }
        Ok(Reader { sections })
    }

    /// Reads section `name` with `read` (which takes its fields from the
    /// front): an error when the section is missing, short, or longer than
    /// what was read (a state of another system).
    pub fn section(&self, name: &str, read: impl FnOnce(&mut &[u8]) -> bool) -> Result<(), String> {
        let Some((_, body)) = self.sections.iter().find(|s| s.0 == name) else {
            return Err(format!("the saved state has no `{name}`"));
        };
        let mut inp = *body;
        if !read(&mut inp) {
            return Err(format!("the saved state's `{name}` is not this system's (too short, a memory of another size, or other media than it was saved over)"));
        }
        if !inp.is_empty() {
            return Err(format!("the saved state's `{name}` is not this system's ({} bytes more)", inp.len()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_reads_back_by_section() {
        let mut w = Writer::new();
        w.section("a", |o| {
            7u32.save(o);
            [true, false].save(o);
        });
        w.section("mem", |o| vec![1u8, 2, 3].save(o));
        let data = w.finish();
        let r = Reader::new(&data).unwrap();
        let (mut x, mut f, mut m) = (0u32, [false; 2], vec![0u8; 3]);
        r.section("mem", |i| m.load(i)).unwrap();
        r.section("a", |i| x.load(i) && f.load(i)).unwrap();
        assert_eq!((x, f, m), (7, [true, false], vec![1, 2, 3]));
        // A memory of another size, a section read short, one missing.
        let mut other = vec![0u8; 4];
        assert!(r.section("mem", |i| other.load(i)).is_err());
        assert!(r.section("a", |i| x.load(i)).is_err());
        assert!(r.section("b", |_| true).is_err());
        assert!(Reader::new(b"nothing").is_err());
    }

    #[test]
    fn media_is_saved_as_what_was_written() {
        // A disk of 2,000 cells the host filled; the machine writes two.
        let host: Vec<u8> = (0..2000u32).map(|i| i as u8).collect();
        let mut cells = host.clone();
        let mut dirty = media_bitmap(cells.len());
        for i in [7usize, 1500] {
            cells[i] = 0xEE;
            media_wrote(&mut dirty, i);
        }
        let mut out = Vec::new();
        save_media(&cells, &dirty, &mut out);
        assert!(out.len() < 2 * (MEDIA_BLOCK + 8) + 32, "two blocks, not the disk: {}", out.len());
        // Loaded over the same media: as saved, the written blocks marked.
        let (mut again, mut d2) = (host.clone(), media_bitmap(host.len()));
        assert!(load_media(&mut again, &mut d2, &mut &out[..]));
        assert_eq!((again, d2), (cells, dirty));
        // Over other media: refused.
        let mut other = host.clone();
        other[900] ^= 1;
        assert!(!load_media(&mut other, &mut media_bitmap(host.len()), &mut &out[..]));
    }
}
