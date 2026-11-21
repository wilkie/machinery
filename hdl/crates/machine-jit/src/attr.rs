#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
//! Where a run's IR comes from (`MACHINE_JIT_ATTR`): the instructions each
//! emitter adds, by the scope it names (`Em::scope_enter`: a lowered fn or
//! unit, a step's phase), not counting those of the scopes within it. A
//! trial of inlining that fails counts under `(failed trial) <its fn>`,
//! and what it emitted is taken back from the scopes it passed through.
//! Only a run's last build counts (one that goes round is built twice).
//! `report` prints the totals; the engine prints them as it is dropped.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

type Tally = HashMap<&'static str, (u64, u64)>;

#[derive(Default)]
struct Cur {
    stack: Vec<&'static str>,
    last: usize,
    tally: Tally,
    /// Trials under way: the tally and the stack's depth where each began,
    /// and the first scope entered within it.
    trials: Vec<(Tally, usize, Option<&'static str>)>,
}

thread_local! {
    static CUR: RefCell<Cur> = RefCell::new(Cur::default());
}
static ALL: Mutex<Option<Tally>> = Mutex::new(None);

pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MACHINE_JIT_ATTR").is_some())
}

impl Cur {
    fn charge(&mut self, n: usize) {
        let name = self.stack.last().copied().unwrap_or("(outside any scope)");
        self.tally.entry(name).or_default().0 += n.saturating_sub(self.last) as u64;
        self.last = n;
    }
}

/// A build begins (with `n` instructions in the function).
pub fn build_begin(n: usize) {
    CUR.with(|c| *c.borrow_mut() = Cur { last: n, ..Cur::default() });
}

/// The build is the one compiled: its counts into the totals.
pub fn build_keep(n: usize) {
    CUR.with(|c| {
        let mut c = c.borrow_mut();
        c.charge(n);
        let mut all = ALL.lock().unwrap();
        let all = all.get_or_insert_with(Tally::new);
        for (k, v) in c.tally.drain() {
            let e = all.entry(k).or_default();
            e.0 += v.0;
            e.1 += v.1;
        }
    });
}

pub fn enter(name: &'static str, n: usize) {
    CUR.with(|c| {
        let mut c = c.borrow_mut();
        c.charge(n);
        c.stack.push(name);
        c.tally.entry(name).or_default().1 += 1;
        if let Some(t) = c.trials.last_mut() {
            t.2.get_or_insert(name);
        }
    });
}

/// A scope named for the one it is in: `what` in `<the scope open>`.
pub fn enter_in(what: &str, n: usize) {
    let outer = CUR.with(|c| c.borrow().stack.last().copied().unwrap_or("(outside any scope)"));
    // (Leaked: a name a pair, and few pairs.)
    thread_local! {
        static NAMES: RefCell<HashMap<(String, &'static str), &'static str>> = RefCell::new(HashMap::new());
    }
    let name = NAMES.with(|m| *m.borrow_mut().entry((what.to_string(), outer)).or_insert_with(|| Box::leak(format!("{what} in {outer}").into_boxed_str())));
    enter(name, n);
}

pub fn exit(n: usize) {
    CUR.with(|c| {
        let mut c = c.borrow_mut();
        c.charge(n);
        c.stack.pop();
    });
}

/// The scopes left open (a step that returned early) are closed.
pub fn reset(n: usize) {
    CUR.with(|c| {
        let mut c = c.borrow_mut();
        c.charge(n);
        c.stack.clear();
    });
}

pub fn trial_begin(n: usize) {
    CUR.with(|c| {
        let mut c = c.borrow_mut();
        c.charge(n);
        let t = (c.tally.clone(), c.stack.len(), None);
        c.trials.push(t);
    });
}

/// The trial under way ended: kept, or (`failed`) taken back.
pub fn trial_end(failed: bool, n: usize) {
    CUR.with(|c| {
        let mut c = c.borrow_mut();
        c.charge(n);
        let Some((before, depth, first)) = c.trials.pop() else { return };
        if !failed {
            return;
        }
        let total = |t: &Tally| t.values().map(|v| v.0).sum::<u64>();
        let wasted = total(&c.tally) - total(&before);
        c.tally = before;
        c.stack.truncate(depth);
        let name: &'static str = Box::leak(format!("(failed trial) {}", first.unwrap_or("?")).into_boxed_str());
        let e = c.tally.entry(name).or_default();
        e.0 += wasted;
        e.1 += 1;
    });
}

/// The totals so far, the largest first.
pub fn report() {
    let all = ALL.lock().unwrap();
    let Some(all) = all.as_ref() else { return };
    let total: u64 = all.values().map(|v| v.0).sum();
    if total == 0 {
        return;
    }
    // (A failed trial's name is leaked once a failure: the same text many times.)
    let mut by: HashMap<&str, (u64, u64)> = HashMap::new();
    for (k, v) in all {
        let e = by.entry(k).or_default();
        e.0 += v.0;
        e.1 += v.1;
    }
    let mut rows: Vec<(&str, (u64, u64))> = by.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1 .0));
    eprintln!("machine-jit attribution: {total} IR instructions emitted");
    eprintln!("{:>9} {:>6} {:>8} {:>6}  scope", "insts", "share", "times", "each");
    for (name, (n, times)) in rows.iter().take(60) {
        eprintln!("{n:>9} {:>5.1}% {times:>8} {:>6.0}  {name}", *n as f64 * 100.0 / total as f64, if *times == 0 { 0.0 } else { *n as f64 / *times as f64 });
    }
}
