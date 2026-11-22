//! Observations (SPEC 12.1): what a system's `observe` records as it runs,
//! and the file `machine conform` compares.
//!
//! An observable is a list of entries in the order they were made: a
//! snapshot each time its trigger was assigned, a digest of each 4,096
//! values written to a memory (and of the rest), or one snapshot at the end.
//! An entry is a hash of the whole and, for a snapshot taken by rows, a hash
//! of each row; for one taken in cells (so many values of a row), a hash of
//! each cell, by which two snapshots are told apart to that grain.

use std::io::{self, Read, Write};

/// How many written values a stream's digest covers.
pub const STREAM_CHUNK: u64 = 4096;

const BASIS: u64 = 0xcbf29ce484222325;
const PRIME: u64 = 0x100000001b3;

#[inline]
fn mix(mut h: u64, v: u128, bytes: usize) -> u64 {
    for b in &v.to_le_bytes()[..bytes] {
        h = (h ^ *b as u64).wrapping_mul(PRIME);
    }
    h
}

/// One entry of an observable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub hash: u64,
    /// A hash a row (a snapshot taken `by` rows; else none).
    pub rows: Vec<u32>,
    /// A stream's unfinished last chunk (where the run ended).
    pub partial: bool,
    /// A hash a cell, row by row (a snapshot taken `in` cells; else none).
    pub cells: Vec<u16>,
}

/// A snapshot of `values` (each its low `bytes` bytes), in rows of `row`
/// values (0: not by rows), each row in cells of `cell` values (0: none; a
/// row's last cell may be shorter).
pub fn snapshot(values: impl Iterator<Item = u128>, bytes: usize, row: usize, cell: usize) -> Entry {
    let mut e = Entry { hash: BASIS, rows: Vec::new(), partial: false, cells: Vec::new() };
    let (mut rh, mut n) = (BASIS, 0usize);
    let (mut ch, mut c) = (BASIS, 0usize);
    let cell = if row == 0 { 0 } else { cell };
    for v in values {
        e.hash = mix(e.hash, v, bytes);
        if row != 0 {
            rh = mix(rh, v, bytes);
            n += 1;
            if cell != 0 {
                ch = mix(ch, v, bytes);
                c += 1;
                if c == cell || n == row {
                    e.cells.push((ch ^ (ch >> 16) ^ (ch >> 32) ^ (ch >> 48)) as u16);
                    ch = BASIS;
                    c = 0;
                }
            }
            if n == row {
                e.rows.push((rh ^ (rh >> 32)) as u32);
                rh = BASIS;
                n = 0;
            }
        }
    }
    if n != 0 {
        e.rows.push((rh ^ (rh >> 32)) as u32);
        if c != 0 {
            e.cells.push((ch ^ (ch >> 16) ^ (ch >> 32) ^ (ch >> 48)) as u16);
        }
    }
    e
}

/// A component's log: the entries its triggers made, by observable, and the
/// streams running.
#[derive(Clone, Debug, Default)]
pub struct Log {
    /// Whether anything is recorded (`System::observe`): off, a trigger
    /// costs a test.
    pub on: bool,
    /// (observable, entry), in the order made.
    pub entries: Vec<(u16, Entry)>,
    /// Per stream: the observable, the running hash, the values so far.
    streams: Vec<(u16, u64, u64)>,
}

impl Log {
    /// An empty log, recording or not.
    pub fn new(on: bool) -> Log {
        Log { on, ..Log::default() }
    }

    /// A trigger was assigned: the observable's snapshot.
    #[inline]
    pub fn snap(&mut self, id: u16, values: impl Iterator<Item = u128>, bytes: usize, row: usize, cell: usize) {
        if !self.on {
            return;
        }
        self.entries.push((id, snapshot(values, bytes, row, cell)));
    }

    /// A value was written to an observed memory.
    #[inline]
    pub fn wrote(&mut self, id: u16, v: u128, bytes: usize) {
        if !self.on {
            return;
        }
        let s = match self.streams.iter_mut().find(|s| s.0 == id) {
            Some(s) => s,
            None => {
                self.streams.push((id, BASIS, 0));
                self.streams.last_mut().unwrap()
            }
        };
        s.1 = mix(s.1, v, bytes);
        s.2 += 1;
        if s.2 % STREAM_CHUNK == 0 {
            let e = Entry { hash: s.1, rows: Vec::new(), partial: false, cells: Vec::new() };
            s.1 = BASIS;
            self.entries.push((id, e));
        }
    }

    /// The observable's entries so far; a stream's unfinished chunk last
    /// (with how many values it holds, so a shorter one differs).
    pub fn of(&self, id: u16) -> Vec<Entry> {
        let mut out: Vec<Entry> = self.entries.iter().filter(|e| e.0 == id).map(|e| e.1.clone()).collect();
        if let Some(s) = self.streams.iter().find(|s| s.0 == id) {
            let rest = s.2 % STREAM_CHUNK;
            if rest != 0 {
                out.push(Entry { hash: mix(s.1, rest as u128, 8), rows: Vec::new(), partial: true, cells: Vec::new() });
            }
        }
        out
    }
}

/// A run's observations: each observable's name and entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub observables: Vec<(String, Vec<Entry>)>,
}

impl Run {
    /// The run as the bytes of its file (`write`, `read`).
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"MOBS3\n");
        out.extend_from_slice(&(self.observables.len() as u32).to_le_bytes());
        for (name, entries) in &self.observables {
            out.extend_from_slice(&(name.len() as u32).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for e in entries {
                out.extend_from_slice(&e.hash.to_le_bytes());
                out.push(e.partial as u8);
                out.extend_from_slice(&(e.rows.len() as u32).to_le_bytes());
                for r in &e.rows {
                    out.extend_from_slice(&r.to_le_bytes());
                }
                out.extend_from_slice(&(e.cells.len() as u32).to_le_bytes());
                for c in &e.cells {
                    out.extend_from_slice(&c.to_le_bytes());
                }
            }
        }
        out
    }

    pub fn write(&self, path: impl AsRef<std::path::Path>) -> io::Result<()> {
        let mut out = io::BufWriter::new(std::fs::File::create(path)?);
        out.write_all(&self.bytes())?;
        out.flush()
    }

    pub fn read(path: impl AsRef<std::path::Path>) -> io::Result<Run> {
        let mut data = Vec::new();
        std::fs::File::open(path)?.read_to_end(&mut data)?;
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "not an observation file");
        let mut at = 0usize;
        let mut take = |n: usize| -> io::Result<&[u8]> {
            let s = data.get(at..at + n).ok_or_else(bad)?;
            at += n;
            Ok(s)
        };
        if take(6)? != b"MOBS3\n" {
            return Err(bad());
        }
        let u32_of = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
        let count = u32_of(take(4)?);
        let mut run = Run::default();
        for _ in 0..count {
            let len = u32_of(take(4)?) as usize;
            let name = String::from_utf8(take(len)?.to_vec()).map_err(|_| bad())?;
            let n = u32_of(take(4)?);
            let mut entries = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let hash = u64::from_le_bytes(take(8)?.try_into().unwrap());
                let partial = take(1)?[0] != 0;
                let rows = u32_of(take(4)?) as usize;
                let rows: Vec<u32> = take(rows * 4)?.chunks_exact(4).map(u32_of).collect();
                let cells = u32_of(take(4)?) as usize;
                let cells = take(cells * 2)?.chunks_exact(2).map(|b| u16::from_le_bytes(b.try_into().unwrap())).collect();
                entries.push(Entry { hash, rows, partial, cells });
            }
            run.observables.push((name, entries));
        }
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_by_rows_hashes_each_row() {
        let a = snapshot([1u128, 2, 3, 4, 5, 6].into_iter(), 1, 3, 0);
        let b = snapshot([1u128, 2, 3, 4, 5, 7].into_iter(), 1, 3, 0);
        assert!(a.cells.is_empty());
        assert_eq!(a.rows.len(), 2);
        assert_eq!(a.rows[0], b.rows[0]);
        assert_ne!(a.rows[1], b.rows[1]);
        assert_ne!(a.hash, b.hash);
    }

    #[test]
    fn a_snapshot_in_cells_hashes_each_cell_of_each_row() {
        // Two rows of five values in cells of two: three cells a row.
        let a = snapshot((0..10u128).into_iter(), 1, 5, 2);
        let mut v: Vec<u128> = (0..10).collect();
        v[7] = 99;
        let b = snapshot(v.into_iter(), 1, 5, 2);
        assert_eq!((a.cells.len(), a.rows.len()), (6, 2));
        let differ: Vec<usize> = (0..6).filter(|i| a.cells[*i] != b.cells[*i]).collect();
        assert_eq!(differ, vec![4], "the second row's second cell");
    }

    #[test]
    fn a_stream_is_digested_by_chunks_and_its_rest() {
        // (Off, nothing is recorded.)
        let mut off = Log::default();
        off.wrote(3, 1, 1);
        off.snap(4, [1u128].into_iter(), 1, 0, 0);
        assert!(off.of(3).is_empty() && off.of(4).is_empty());
        let mut l = Log::new(true);
        for i in 0..STREAM_CHUNK + 10 {
            l.wrote(3, i as u128, 1);
        }
        let e = l.of(3);
        assert_eq!(e.len(), 2, "a chunk and the rest");
        let mut m = Log::new(true);
        for i in 0..STREAM_CHUNK + 11 {
            m.wrote(3, i as u128, 1);
        }
        assert_eq!(m.of(3)[0], e[0]);
        assert_ne!(m.of(3)[1], e[1], "a longer rest differs");
    }

    #[test]
    fn a_run_reads_back_as_written() {
        let run = Run { observables: vec![("picture".into(), vec![snapshot([9u128; 8].into_iter(), 4, 4, 2)]), ("ram".into(), vec![])] };
        let path = std::env::temp_dir().join(format!("machine-observe-test-{}", std::process::id()));
        run.write(&path).unwrap();
        assert_eq!(Run::read(&path).unwrap(), run);
        let _ = std::fs::remove_file(path);
    }
}
