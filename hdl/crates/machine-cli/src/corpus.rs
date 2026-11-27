//! A conformance corpus's manifest (SPEC 12.3): a workload named by what
//! it is made of, and the states the accurate machine reaches running it.
//!
//! A manifest is lines of words (`#` starts a comment); paths are from the
//! manifest's own directory:
//!
//! ```text
//! system At386Vga
//! source ../targets/pc/pc.machine ../targets/i386/board.machine
//! harness ../targets/i386/at386_test.rs
//! test play_disk
//! from reference                  # the profile that derives the states
//! profiles jit,blocks,lazy        # those compared from them
//! media PLAY_DISK ../../media/built/lemm.img <sha-256>
//! derive PLAY_STEPS 300000000     # the deriving run's environment
//! derive STATE_EVERY 25000000
//! stretch PLAY_STEPS 2000000      # each compared stretch's
//! state state-000025000000 <fingerprint>
//! ```
//!
//! Nothing a manifest names is in the repository but the description; the
//! states are derived from power-on, and a `state` line holds a
//! fingerprint (64-bit FNV-1a, in hex) of the saved state the deriving
//! profile reaches, so a clone knows it derived the same ones.

use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Manifest {
    pub path: PathBuf,
    pub system: String,
    pub sources: Vec<PathBuf>,
    pub harness: PathBuf,
    /// `harness FILE as CRATE`: the crate the harness names the system's
    /// by, when it was written for another system of the same shape.
    pub harness_as: Option<String>,
    pub test: String,
    pub from: String,
    pub profiles: Vec<String>,
    /// (the harness's variable, the file, its SHA-256 in hex).
    pub media: Vec<(String, PathBuf, String)>,
    pub derive: Vec<(String, String)>,
    pub stretch: Vec<(String, String)>,
    /// (a state's name: its file's stem; its fingerprint).
    pub states: Vec<(String, u64)>,
}

impl Manifest {
    pub fn read(path: &Path) -> Result<Manifest, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
        Manifest::parse(path, &text)
    }

    pub fn parse(path: &Path, text: &str) -> Result<Manifest, String> {
        let dir = path.parent().unwrap_or(Path::new("."));
        let mut m = Manifest { path: path.to_path_buf(), ..Manifest::default() };
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("");
            let w: Vec<&str> = line.split_whitespace().collect();
            let Some((key, rest)) = w.split_first() else { continue };
            let bad = |what: &str| format!("{}:{}: {what}", path.display(), n + 1);
            let one = |what: &str| -> Result<String, String> {
                match rest {
                    [v] => Ok(v.to_string()),
                    _ => Err(bad(&format!("`{key}` takes {what}"))),
                }
            };
            match *key {
                "system" => m.system = one("a system's name")?,
                "source" if !rest.is_empty() => m.sources.extend(rest.iter().map(|p| dir.join(p))),
                "harness" => match rest {
                    [file, "as", name] => {
                        m.harness = dir.join(file);
                        m.harness_as = Some(name.to_string());
                    }
                    _ => m.harness = dir.join(one("a test file (and `as` the crate it names)")?),
                },
                "test" => m.test = one("a test's name")?,
                "from" => m.from = one("a profile")?,
                "profiles" => m.profiles = one("profiles, comma-separated")?.split(',').filter(|p| !p.is_empty()).map(str::to_string).collect(),
                "media" => match rest {
                    [var, file, sum] if sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        m.media.push((var.to_string(), dir.join(file), sum.to_ascii_lowercase()))
                    }
                    _ => return Err(bad("`media` takes a variable, a file and its SHA-256")),
                },
                "derive" | "stretch" => match rest {
                    [var, value] => if *key == "derive" { &mut m.derive } else { &mut m.stretch }.push((var.to_string(), value.to_string())),
                    _ => return Err(bad(&format!("`{key}` takes a variable and its value"))),
                },
                "state" => match rest {
                    [name, print] => {
                        let print = u64::from_str_radix(print, 16).map_err(|_| bad("a fingerprint is 16 hex digits"))?;
                        m.states.push((name.to_string(), print))
                    }
                    _ => return Err(bad("`state` takes a name and a fingerprint")),
                },
                _ => return Err(bad(&format!("unknown `{key}`"))),
            }
        }
        for (what, missing) in [
            ("system", m.system.is_empty()),
            ("source", m.sources.is_empty()),
            ("harness", m.harness.as_os_str().is_empty()),
            ("test", m.test.is_empty()),
            ("from", m.from.is_empty()),
            ("profiles", m.profiles.is_empty()),
        ] {
            if missing {
                return Err(format!("{}: no `{what}`", path.display()));
            }
        }
        Ok(m)
    }

    /// The manifest's name: its file's stem.
    pub fn name(&self) -> String {
        self.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "corpus".into())
    }

    /// Each medium is there and is the one named: else what to do.
    pub fn check_media(&self) -> Result<(), String> {
        for (var, file, sum) in &self.media {
            let data = std::fs::read(file).map_err(|_| format!("no `{}` ({var}): fetch and build the media (`sh media/fetch.sh && sh media/build.sh`)", file.display()))?;
            let have = hex(&sha256(&data));
            if &have != sum {
                return Err(format!("`{}` ({var}) is not the one the corpus names: SHA-256 {have}, not {sum}", file.display()));
            }
        }
        Ok(())
    }

    /// The saved states in `dir`, by name, with their fingerprints.
    pub fn derived(dir: &Path) -> Vec<(String, u64)> {
        let mut out: Vec<(String, u64)> = std::fs::read_dir(dir)
            .map(|it| {
                it.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "bin"))
                    .filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), fnv64(&std::fs::read(&p).ok()?))))
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    /// The manifest written again with `states` as its `state` lines (the
    /// rest as it was).
    pub fn record(&self, states: &[(String, u64)]) -> Result<(), String> {
        let text = std::fs::read_to_string(&self.path).map_err(|e| format!("cannot read `{}`: {e}", self.path.display()))?;
        let mut out: String = text.lines().filter(|l| l.split_whitespace().next() != Some("state")).map(|l| format!("{l}\n")).collect();
        while out.ends_with("\n\n") {
            out.pop();
        }
        for (name, print) in states {
            out.push_str(&format!("state {name} {print:016x}\n"));
        }
        std::fs::write(&self.path, out).map_err(|e| format!("cannot write `{}`: {e}", self.path.display()))
    }
}

pub fn fnv64(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 (FIPS 180-4), for a medium's identity as its archive gives it.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
        0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
        0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
        0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
        0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
        0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut tail = data[data.len() - data.len() % 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in data.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(c.try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (o, v) in out.chunks_exact_mut(4).zip(h) {
        o.copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_the_standards() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // Two blocks, and a length that pads into another.
        assert_eq!(
            hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(hex(&sha256(&[b'a'; 1_000])), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    #[test]
    fn a_manifest_is_read_and_its_faults_named() {
        let sum = "a".repeat(64);
        let text = format!(
            "# a case\nsystem S\nsource a.machine b.machine\nharness t.rs\ntest play\nfrom reference\nprofiles jit,blocks\n\
             media PLAY_DISK ../d.img {sum}\nderive PLAY_STEPS 100 # steps\nstretch PLAY_STEPS 10\nstate state-000000000050 00000000000000ff\n"
        );
        let m = Manifest::parse(Path::new("corpus/x.corpus"), &text).unwrap();
        assert_eq!((m.system.as_str(), m.test.as_str(), m.from.as_str(), m.name().as_str()), ("S", "play", "reference", "x"));
        assert_eq!(m.sources, vec![PathBuf::from("corpus/a.machine"), PathBuf::from("corpus/b.machine")]);
        assert_eq!(m.profiles, vec!["jit", "blocks"]);
        assert_eq!(m.media, vec![("PLAY_DISK".to_string(), PathBuf::from("corpus/../d.img"), sum)]);
        assert_eq!(m.derive, vec![("PLAY_STEPS".to_string(), "100".to_string())]);
        assert_eq!(m.stretch, vec![("PLAY_STEPS".to_string(), "10".to_string())]);
        assert_eq!(m.states, vec![("state-000000000050".to_string(), 0xff)]);
        let e = |t: &str| Manifest::parse(Path::new("x.corpus"), t).unwrap_err();
        assert!(e("system S\n").contains("no `source`"));
        assert!(e("media PLAY_DISK d.img abc\n").contains("x.corpus:1"));
        assert!(e("sistem S\n").contains("unknown `sistem`"));
        assert!(e("state a zz\n").contains("fingerprint"));
    }
}
