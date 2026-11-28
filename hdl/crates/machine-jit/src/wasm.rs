//! A WebAssembly backend (`back::Back`): a run's function recorded as
//! blocks of simple instructions, then written as one module's bytes.
//!
//! The module imports the emulator's linear memory (`env.memory`) and its
//! table of functions (`env.table`) and exports the run as `run`:
//! `(machine: i32, from: i32) -> i32`. The machine is at an address of
//! that memory, at the `wasm32` layout's offsets; a shim is called through
//! the table by its index (which is what a function's address is there).
//!
//! Values: a value is a local. `I8` and `I16` are `i32`s kept
//! zero-extended; `I64` is `i64`; `I128` is not written (a run that needs
//! one is not compiled: `finish` answers None).
//!
//! Control: the blocks are written as nested `block`s, `loop`s and
//! `if`s made from the control flow's shape (its dominator tree, as
//! Ramsey's "Beyond Relooper" has it): a block whose only way in is one
//! jump is written where that jump is; one reached by several is written
//! after a `block` they `br` out of; one jumped back to heads a `loop`.
//! That needs the flow to be reducible, which the emitter's is; if it
//! were not, every block becomes an arm of one `br_table` in a loop (a
//! jump sets the label and goes round), which is any flow at all.

use crate::back::{Back, Blk, Cc, Sig, Val, Var, T};

#[derive(Clone, Copy, Debug)]
enum Bin {
    Add,
    Sub,
    Mul,
    UDiv,
    URem,
    SDiv,
    SRem,
    And,
    Or,
    Xor,
    Shl,
    UShr,
    SShr,
}

#[derive(Clone, Copy, Debug)]
enum Un {
    Neg,
    Not,
    Clz,
    Ctz,
    Popcnt,
}

#[derive(Clone, Debug)]
enum Inst {
    Const(Val, i64),
    Bin(Val, Bin, Val, Val),
    BinImm(Val, Bin, Val, i64),
    Un(Val, Un, Val),
    Icmp(Val, Cc, Val, Val),
    IcmpImm(Val, Cc, Val, i64),
    Select(Val, Val, Val, Val),
    UExt(Val, Val),
    SExt(Val, Val),
    Reduce(Val, Val),
    Load(Val, Val, i32),
    Store(Val, Val, i32),
    Call(Val, Sig, Val, Vec<Val>),
    DefVar(Var, Val),
    UseVar(Val, Var),
}

#[derive(Clone, Debug)]
enum Term {
    Jump(Blk, Vec<Val>),
    Brif(Val, Blk, Vec<Val>, Blk, Vec<Val>),
    Switch(Val, Vec<(u128, Blk)>, Blk),
    Ret(Val),
    Trap,
}

#[derive(Default)]
struct Block {
    params: Vec<Val>,
    /// Each with its number among all the function's instructions.
    insts: Vec<(usize, Inst)>,
    term: Option<Term>,
    cold: bool,
}

/// The function being recorded.
pub struct Wasm {
    blocks: Vec<Block>,
    cur: Option<u32>,
    /// A value's type.
    tys: Vec<T>,
    vars: Vec<T>,
    sigs: Vec<(Vec<T>, T)>,
    /// Where a constant was made (`reconst`).
    consts: std::collections::HashMap<u32, (u32, usize)>,
    n_insts: usize,
    /// Something was asked for that is not written (an `I128`).
    unsupported: Option<&'static str>,
}

impl Wasm {
    /// A function, its entry block current: its two parameters (the
    /// machine's address, the step to enter at).
    pub fn new() -> (Wasm, Val, Val) {
        let w = Wasm { blocks: vec![Block::default()], cur: Some(0), tys: vec![T::I32, T::I32], vars: Vec::new(), sigs: Vec::new(), consts: Default::default(), n_insts: 0, unsupported: None };
        (w, Val(0), Val(1))
    }

    /// Something is asked for that is not written: the first such.
    fn no(&mut self, what: &'static str) {
        self.unsupported.get_or_insert(what);
    }

    /// What the function needs that is not written, if anything.
    pub fn unsupported(&self) -> Option<&'static str> {
        self.unsupported
    }

    fn val(&mut self, t: T) -> Val {
        if t == T::I128 {
            self.no("a 128-bit value");
        }
        self.tys.push(t);
        Val(self.tys.len() as u32 - 1)
    }

    fn push(&mut self, i: Inst) {
        let n = self.n_insts;
        // (Counted as Cranelift counts: the emitter sizes its trials of
        // inlining by the count, and must decide alike whatever it emits
        // to. A variable defined or used is no instruction there.)
        if !matches!(i, Inst::DefVar(..) | Inst::UseVar(..)) {
            self.n_insts += 1;
        }
        if let Some(b) = self.cur {
            let blk = &mut self.blocks[b as usize];
            if blk.term.is_none() {
                blk.insts.push((n, i));
            }
        }
    }

    fn end(&mut self, t: Term) {
        self.n_insts += 1;
        if let Some(b) = self.cur {
            let blk = &mut self.blocks[b as usize];
            if blk.term.is_none() {
                blk.term = Some(t);
            }
        }
    }

    fn bin(&mut self, op: Bin, a: Val, b: Val) -> Val {
        let d = self.val(self.tys[a.0 as usize]);
        self.push(Inst::Bin(d, op, a, b));
        d
    }

    fn bin_imm(&mut self, op: Bin, a: Val, c: i64) -> Val {
        let d = self.val(self.tys[a.0 as usize]);
        self.push(Inst::BinImm(d, op, a, c));
        d
    }

    fn un(&mut self, op: Un, a: Val) -> Val {
        let d = self.val(self.tys[a.0 as usize]);
        self.push(Inst::Un(d, op, a));
        d
    }

    /// Whether its control flow has a shape (is reducible): written as
    /// nested blocks and loops; else by a label.
    pub fn shaped(&self) -> bool {
        Shape::of(self).is_some()
    }

    /// Whether the function calls out (a shim, by the table).
    pub fn calls(&self) -> bool {
        self.blocks.iter().any(|b| b.insts.iter().any(|(_, i)| matches!(i, Inst::Call(..))))
    }

    /// The module's bytes: the run as `run`, the memory and the table
    /// imported from `env`. None if the function needs what is not
    /// written.
    pub fn finish(self) -> Option<Vec<u8>> {
        if self.unsupported.is_some() {
            return None;
        }
        Some(Writer::new(&self).module())
    }
}

fn leb_u(out: &mut Vec<u8>, mut x: u64) {
    loop {
        let b = (x & 0x7f) as u8;
        x >>= 7;
        if x == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn leb_s(out: &mut Vec<u8>, mut x: i64) {
    loop {
        let b = (x & 0x7f) as u8;
        x >>= 7;
        let done = (x == 0 && b & 0x40 == 0) || (x == -1 && b & 0x40 != 0);
        if done {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    leb_u(out, body.len() as u64);
    out.extend_from_slice(body);
}

fn name(out: &mut Vec<u8>, s: &str) {
    leb_u(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

const I32: u8 = 0x7f;
const I64: u8 = 0x7e;

fn wide(t: T) -> bool {
    matches!(t, T::I64 | T::I128)
}

fn vt(t: T) -> u8 {
    if wide(t) {
        I64
    } else {
        I32
    }
}

/// What is around the code being written: a branch's label is its
/// place from the innermost.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctx {
    If,
    /// A `loop` headed by a block: a jump back to it branches here.
    Loop(u32),
    /// A `block` a block follows: a jump to it branches here.
    Block(u32),
}

/// The control flow's shape.
struct Shape {
    /// A block's place in reverse postorder (`u32::MAX`: not reached).
    rpo: Vec<u32>,
    /// The blocks a block immediately dominates, in reverse postorder.
    kids: Vec<Vec<u32>>,
    /// Reached by several forward jumps.
    merge: Vec<bool>,
    /// Jumped back to.
    head: Vec<bool>,
    /// The blocks it dominates, itself among them.
    size: Vec<u32>,
}

impl Shape {
    fn succs(b: &Block) -> Vec<u32> {
        match &b.term {
            Some(Term::Jump(d, _)) => vec![d.0],
            Some(Term::Brif(_, t, _, f, _)) => vec![t.0, f.0],
            Some(Term::Switch(_, arms, d)) => arms.iter().map(|a| a.1 .0).chain([d.0]).collect(),
            _ => Vec::new(),
        }
    }

    /// None if the flow is not reducible (a jump back to a block that
    /// does not dominate where it comes from).
    fn of(w: &Wasm) -> Option<Shape> {
        let n = w.blocks.len();
        let succs: Vec<Vec<u32>> = w.blocks.iter().map(Self::succs).collect();
        // Postorder from the entry, without recursion.
        let mut post: Vec<u32> = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        let mut stack: Vec<(u32, usize)> = vec![(0, 0)];
        seen[0] = true;
        while let Some((b, i)) = stack.last().copied() {
            if let Some(s) = succs[b as usize].get(i).copied() {
                stack.last_mut().unwrap().1 += 1;
                if !seen[s as usize] {
                    seen[s as usize] = true;
                    stack.push((s, 0));
                }
            } else {
                post.push(b);
                stack.pop();
            }
        }
        let order: Vec<u32> = post.iter().rev().copied().collect();
        let mut rpo = vec![u32::MAX; n];
        for (k, b) in order.iter().enumerate() {
            rpo[*b as usize] = k as u32;
        }
        let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
        for b in &order {
            for s in &succs[*b as usize] {
                preds[*s as usize].push(*b);
            }
        }
        // Immediate dominators (Cooper, Harvey and Kennedy).
        let mut idom = vec![u32::MAX; n];
        idom[0] = 0;
        let meet = |idom: &[u32], mut a: u32, mut b: u32| {
            while a != b {
                while rpo[a as usize] > rpo[b as usize] {
                    a = idom[a as usize];
                }
                while rpo[b as usize] > rpo[a as usize] {
                    b = idom[b as usize];
                }
            }
            a
        };
        let mut changed = true;
        while changed {
            changed = false;
            for b in order.iter().skip(1) {
                let mut d = u32::MAX;
                for p in &preds[*b as usize] {
                    if idom[*p as usize] == u32::MAX {
                        continue;
                    }
                    d = if d == u32::MAX { *p } else { meet(&idom, d, *p) };
                }
                if d != idom[*b as usize] {
                    idom[*b as usize] = d;
                    changed = true;
                }
            }
        }
        let dominates = |a: u32, mut b: u32| loop {
            if a == b {
                return true;
            }
            if b == 0 {
                return false;
            }
            b = idom[b as usize];
        };
        let mut merge = vec![false; n];
        let mut head = vec![false; n];
        for b in &order {
            let mut forward = 0;
            for p in &preds[*b as usize] {
                if rpo[*p as usize] >= rpo[*b as usize] {
                    if !dominates(*b, *p) {
                        return None;
                    }
                    head[*b as usize] = true;
                } else {
                    forward += 1;
                }
            }
            merge[*b as usize] = forward >= 2;
        }
        let mut kids: Vec<Vec<u32>> = vec![Vec::new(); n];
        let mut size = vec![1u32; n];
        for b in order.iter().skip(1) {
            kids[idom[*b as usize] as usize].push(*b);
        }
        for b in order.iter().skip(1).rev() {
            size[idom[*b as usize] as usize] += size[*b as usize];
        }
        Some(Shape { rpo, kids, merge, head, size })
    }
}

/// The value an instruction makes.
fn made(i: &Inst) -> Option<Val> {
    match i {
        Inst::Const(d, _) | Inst::Bin(d, ..) | Inst::BinImm(d, ..) | Inst::Un(d, ..) | Inst::Icmp(d, ..) | Inst::IcmpImm(d, ..) | Inst::Select(d, ..) => Some(*d),
        Inst::UExt(d, _) | Inst::SExt(d, _) | Inst::Reduce(d, _) | Inst::Load(d, ..) | Inst::Call(d, ..) | Inst::UseVar(d, _) => Some(*d),
        Inst::Store(..) | Inst::DefVar(..) => None,
    }
}

/// The values an instruction reads.
fn reads(i: &Inst, f: &mut impl FnMut(Val)) {
    match i {
        Inst::Const(..) | Inst::UseVar(..) => {}
        Inst::Bin(_, _, a, b) | Inst::Icmp(_, _, a, b) => {
            f(*a);
            f(*b);
        }
        Inst::BinImm(_, _, a, _) | Inst::Un(_, _, a) | Inst::IcmpImm(_, _, a, _) | Inst::UExt(_, a) | Inst::SExt(_, a) | Inst::Reduce(_, a) | Inst::Load(_, a, _) | Inst::DefVar(_, a) => f(*a),
        Inst::Select(_, c, a, b) => {
            f(*c);
            f(*a);
            f(*b);
        }
        Inst::Store(v, base, _) => {
            f(*v);
            f(*base);
        }
        Inst::Call(_, _, g, args) => {
            f(*g);
            for a in args {
                f(*a);
            }
        }
    }
}

/// The values a block's end reads.
fn term_reads(t: &Term, f: &mut impl FnMut(Val)) {
    match t {
        Term::Jump(_, args) => args.iter().for_each(|a| f(*a)),
        Term::Brif(c, _, a, _, b) => {
            f(*c);
            a.iter().chain(b).for_each(|a| f(*a));
        }
        Term::Switch(v, ..) | Term::Ret(v) => f(*v),
        Term::Trap => {}
    }
}

struct Writer<'a> {
    w: &'a Wasm,
    /// A value's local, a variable's.
    val_local: Vec<u32>,
    var_local: Vec<u32>,
    label: u32,
    n32: u32,
    n64: u32,
    code: Vec<u8>,
    /// The blocks in the order written, and each loop's first and last
    /// place in it (noted as the function is written).
    order: Vec<u32>,
    loops: Vec<(u32, u32)>,
    /// Written with every block an arm of one `br_table` in a loop.
    by_label: bool,
}

impl<'a> Writer<'a> {
    fn new(w: &'a Wasm) -> Self {
        let mut me = Writer { w, val_local: Vec::new(), var_local: Vec::new(), label: 0, n32: 0, n64: 0, code: Vec::new(), order: Vec::new(), loops: Vec::new(), by_label: false };
        me.assign(false);
        me
    }

    /// The locals. A value shares a local with others: one is taken
    /// where the value is made and given back after the instruction that
    /// reads it last, if that is in the block that makes it; if other
    /// blocks read it (`laid`: the blocks' order as written is known, and
    /// the loops), after the last of the blocks that read it, or after
    /// the outermost loop that holds such a block and not the one that
    /// makes it (the loop comes round to that block again). A block's
    /// parameter and a variable keep a local of their own. (An engine's
    /// quick compiler keeps a state of every local at every join: with a
    /// local a value, a long run's function, of some 18,000, took it a
    /// fifth of a second.)
    fn assign(&mut self, laid: bool) {
        let w = self.w;
        const NONE: u32 = u32::MAX;
        let nv = w.tys.len();
        // Where each block is written (not written: NONE), and the
        // innermost loop about each place.
        let mut pos = vec![NONE; w.blocks.len()];
        let order: Vec<u32> = if laid { self.order.clone() } else { (0..w.blocks.len() as u32).collect() };
        for (k, b) in order.iter().enumerate() {
            pos[*b as usize] = k as u32;
        }
        let mut inner = vec![NONE; order.len()];
        let mut outer_of = vec![NONE; self.loops.len()];
        if laid {
            // (Loops are noted as they close: an inner one before the one about it.)
            for (l, (s, e)) in self.loops.iter().enumerate() {
                for k in *s..=*e {
                    if inner[k as usize] == NONE {
                        inner[k as usize] = l as u32;
                    } else {
                        let mut m = inner[k as usize] as usize;
                        while outer_of[m] != NONE && outer_of[m] != l as u32 {
                            m = outer_of[m] as usize;
                        }
                        if m != l {
                            outer_of[m] = l as u32;
                        }
                    }
                }
            }
        }
        let mut home = vec![NONE; nv];
        let mut apart = vec![false; nv];
        for (b, blk) in w.blocks.iter().enumerate() {
            for p in &blk.params {
                apart[p.0 as usize] = true;
            }
            for (_, i) in &blk.insts {
                if let Some(d) = made(i) {
                    home[d.0 as usize] = b as u32;
                }
            }
        }
        // The last place a value is read (its own block's, if no other reads it).
        let mut until = vec![0u32; nv];
        for v in 0..nv {
            if home[v] != NONE {
                until[v] = pos[home[v] as usize];
            }
        }
        for (b, blk) in w.blocks.iter().enumerate() {
            let at = pos[b];
            let loops = &self.loops;
            let mut read = |v: Val| {
                let v = v.0 as usize;
                if home[v] == b as u32 || apart[v] {
                    return;
                }
                if !laid || home[v] == NONE || at == NONE || pos[home[v] as usize] == NONE || pos[home[v] as usize] > at {
                    apart[v] = true;
                    return;
                }
                let from = pos[home[v] as usize];
                let mut end = at;
                let mut l = inner[at as usize];
                while l != NONE {
                    let (s, e) = loops[l as usize];
                    if s > from {
                        end = end.max(e);
                    }
                    l = outer_of[l as usize];
                }
                until[v] = until[v].max(end);
            };
            for (_, i) in &blk.insts {
                reads(i, &mut read);
            }
            if let Some(t) = &blk.term {
                term_reads(t, &mut read);
            }
        }
        // (A slot is a local's place among those of its width; the `i64`s
        // are numbered after all the `i32`s, once those are counted.)
        let (mut n32, mut n64) = (0u32, 0u32);
        let mut slot = vec![NONE; nv];
        let mut free: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
        let mut last: Vec<u32> = vec![0; nv];
        let mut after: Vec<Vec<u32>> = vec![Vec::new(); order.len() + 1];
        for (k, b) in order.iter().enumerate() {
            for v in std::mem::take(&mut after[k]) {
                free[wide(w.tys[v as usize]) as usize].push(slot[v as usize]);
            }
            let blk = &w.blocks[*b as usize];
            let n = blk.insts.len();
            for (x, (_, i)) in blk.insts.iter().enumerate() {
                if let Some(d) = made(i) {
                    last[d.0 as usize] = x as u32;
                }
                reads(i, &mut |v: Val| last[v.0 as usize] = x as u32);
            }
            if let Some(t) = &blk.term {
                term_reads(t, &mut |v: Val| last[v.0 as usize] = n as u32);
            }
            let mut ends: Vec<Vec<u32>> = vec![Vec::new(); n + 1];
            for (x, (_, i)) in blk.insts.iter().enumerate() {
                if let Some(d) = made(i) {
                    let v = d.0 as usize;
                    if v >= 2 && !apart[v] && slot[v] == NONE && home[v] == *b {
                        let c = wide(w.tys[v]) as usize;
                        slot[v] = match free[c].pop() {
                            Some(l) => l,
                            None if c == 0 => {
                                n32 += 1;
                                n32 - 1
                            }
                            None => {
                                n64 += 1;
                                n64 - 1
                            }
                        };
                        if until[v] == k as u32 {
                            ends[last[v] as usize].push(v as u32);
                        } else {
                            after[until[v] as usize + 1].push(v as u32);
                        }
                    }
                }
                for v in std::mem::take(&mut ends[x]) {
                    free[wide(w.tys[v as usize]) as usize].push(slot[v as usize]);
                }
            }
            // (Read by the block's end: free for the next block.)
            for v in std::mem::take(&mut ends[n]) {
                free[wide(w.tys[v as usize]) as usize].push(slot[v as usize]);
            }
        }
        // Those with a local of their own; the variables; the label of
        // the block to run.
        for v in 2..nv {
            if slot[v] == NONE {
                let c = wide(w.tys[v]) as usize;
                let n = if c == 0 { &mut n32 } else { &mut n64 };
                slot[v] = *n;
                *n += 1;
            }
        }
        let mut var_slot = vec![0u32; w.vars.len()];
        for (i, t) in w.vars.iter().enumerate() {
            let n = if wide(*t) { &mut n64 } else { &mut n32 };
            var_slot[i] = *n;
            *n += 1;
        }
        let label = 2 + n32;
        n32 += 1;
        // The two parameters, then the `i32`s, then the `i64`s.
        let place = |t: T, s: u32| if wide(t) { 2 + n32 + s } else { 2 + s };
        self.val_local = (0..nv).map(|v| if v < 2 { v as u32 } else { place(w.tys[v], slot[v]) }).collect();
        self.var_local = w.vars.iter().enumerate().map(|(i, t)| place(*t, var_slot[i])).collect();
        self.label = label;
        self.n32 = n32;
        self.n64 = n64;
    }

    fn ty(&self, v: Val) -> T {
        self.w.tys[v.0 as usize]
    }

    fn op(&mut self, b: u8) {
        self.code.push(b);
    }

    fn get(&mut self, v: Val) {
        self.op(0x20);
        leb_u(&mut self.code, self.val_local[v.0 as usize] as u64);
    }

    fn set(&mut self, v: Val) {
        self.op(0x21);
        leb_u(&mut self.code, self.val_local[v.0 as usize] as u64);
    }

    fn const_of(&mut self, t: T, c: i64) {
        if wide(t) {
            self.op(0x42);
            leb_s(&mut self.code, c);
        } else {
            let m = match t {
                T::I8 => c & 0xff,
                T::I16 => c & 0xffff,
                _ => c as i32 as i64,
            };
            self.op(0x41);
            leb_s(&mut self.code, m as i32 as i64);
        }
    }

    /// The `i32` on the stack, an `I8` or `I16`, cut to its width.
    fn narrow(&mut self, t: T) {
        let m = match t {
            T::I8 => 0xff,
            T::I16 => 0xffff,
            _ => return,
        };
        self.op(0x41);
        leb_s(&mut self.code, m);
        self.op(0x71);
    }

    /// The `i32` on the stack, an `I8` or `I16` zero-extended, made the
    /// signed value it stands for.
    fn signed(&mut self, t: T) {
        match t {
            T::I8 => self.op(0xc0),
            T::I16 => self.op(0xc1),
            _ => {}
        }
    }

    /// `v`, as a shift's amount for a value of type `t` (within its width).
    fn amount(&mut self, v: Val, t: T) {
        self.get(v);
        match (wide(self.ty(v)), wide(t)) {
            (true, false) => self.op(0xa7),
            (false, true) => self.op(0xad),
            _ => {}
        }
        if !wide(t) && t != T::I32 {
            self.op(0x41);
            leb_s(&mut self.code, t.bits() as i64 - 1);
            self.op(0x71);
        }
    }

    fn bin(&mut self, d: Val, op: Bin, a: Val, b: Option<Val>, imm: i64) {
        let t = self.ty(a);
        let w = wide(t);
        let sign = matches!(op, Bin::SDiv | Bin::SRem | Bin::SShr);
        self.get(a);
        if sign {
            self.signed(t);
        }
        match (op, b) {
            (Bin::Shl | Bin::UShr | Bin::SShr, Some(b)) => self.amount(b, t),
            (Bin::Shl | Bin::UShr | Bin::SShr, None) => {
                // (An amount within the width, as an `i32` or `i64`.)
                let c = imm & (t.bits() as i64 - 1);
                if w {
                    self.op(0x42);
                } else {
                    self.op(0x41);
                }
                leb_s(&mut self.code, c);
            }
            (_, Some(b)) => {
                self.get(b);
                if sign {
                    self.signed(t);
                }
            }
            (_, None) => {
                // (The constant as the value's type takes it: signed
                // operations see its sign.)
                let c = if sign && !w {
                    match t {
                        T::I8 => imm as i8 as i64,
                        T::I16 => imm as i16 as i64,
                        _ => imm as i32 as i64,
                    }
                } else if w {
                    imm
                } else {
                    imm as i32 as i64
                };
                if w {
                    self.op(0x42);
                } else {
                    self.op(0x41);
                }
                leb_s(&mut self.code, c);
            }
        }
        let base: u8 = if w { 0x7c } else { 0x6a };
        // i32.add 6a, sub 6b, mul 6c, div_s 6d, div_u 6e, rem_s 6f, rem_u
        // 70, and 71, or 72, xor 73, shl 74, shr_s 75, shr_u 76 (i64: 7c..).
        let k = match op {
            Bin::Add => 0,
            Bin::Sub => 1,
            Bin::Mul => 2,
            Bin::SDiv => 3,
            Bin::UDiv => 4,
            Bin::SRem => 5,
            Bin::URem => 6,
            Bin::And => 7,
            Bin::Or => 8,
            Bin::Xor => 9,
            Bin::Shl => 10,
            Bin::SShr => 11,
            Bin::UShr => 12,
        };
        self.op(base + k);
        if !matches!(op, Bin::And | Bin::Or | Bin::Xor | Bin::UShr | Bin::UDiv | Bin::URem) {
            self.narrow(t);
        }
        self.set(d);
    }

    fn cmp(&mut self, d: Val, cc: Cc, a: Val, b: Option<Val>, imm: i64) {
        let t = self.ty(a);
        let w = wide(t);
        let sign = matches!(cc, Cc::SignedLessThan | Cc::SignedLessThanOrEqual | Cc::SignedGreaterThan | Cc::SignedGreaterThanOrEqual);
        self.get(a);
        if sign {
            self.signed(t);
        }
        match b {
            Some(b) => {
                self.get(b);
                if sign {
                    self.signed(t);
                }
            }
            None => {
                if w {
                    self.op(0x42);
                    leb_s(&mut self.code, imm);
                } else {
                    let c = match (t, sign) {
                        (T::I8, true) => imm as i8 as i64,
                        (T::I16, true) => imm as i16 as i64,
                        (T::I8, false) => imm & 0xff,
                        (T::I16, false) => imm & 0xffff,
                        _ => imm as i32 as i64,
                    };
                    self.op(0x41);
                    leb_s(&mut self.code, c as i32 as i64);
                }
            }
        }
        // i32: eq 46, ne 47, lt_s 48, lt_u 49, gt_s 4a, gt_u 4b, le_s 4c,
        // le_u 4d, ge_s 4e, ge_u 4f; i64: eq 51 ... ge_u 5a.
        let k = match cc {
            Cc::Equal => 0,
            Cc::NotEqual => 1,
            Cc::SignedLessThan => 2,
            Cc::UnsignedLessThan => 3,
            Cc::SignedGreaterThan => 4,
            Cc::UnsignedGreaterThan => 5,
            Cc::SignedLessThanOrEqual => 6,
            Cc::UnsignedLessThanOrEqual => 7,
            Cc::SignedGreaterThanOrEqual => 8,
            Cc::UnsignedGreaterThanOrEqual => 9,
        };
        self.op(if w { 0x51 } else { 0x46 } + k);
        self.set(d);
    }

    /// An address (a value the code computed, of either width) as an `i32`.
    fn addr(&mut self, v: Val) {
        self.get(v);
        if wide(self.ty(v)) {
            self.op(0xa7);
        }
    }

    fn memarg(&mut self, align: u32, off: i32) {
        leb_u(&mut self.code, align as u64);
        leb_u(&mut self.code, off as u32 as u64);
    }

    fn inst(&mut self, i: &Inst) {
        match i {
            Inst::Const(d, c) => {
                self.const_of(self.ty(*d), *c);
                self.set(*d);
            }
            Inst::Bin(d, op, a, b) => self.bin(*d, *op, *a, Some(*b), 0),
            Inst::BinImm(d, op, a, c) => self.bin(*d, *op, *a, None, *c),
            Inst::Un(d, op, a) => {
                let t = self.ty(*a);
                let w = wide(t);
                match op {
                    Un::Neg => {
                        self.const_of(if w { T::I64 } else { T::I32 }, 0);
                        self.get(*a);
                        self.op(if w { 0x7d } else { 0x6b });
                        self.narrow(t);
                    }
                    Un::Not => {
                        self.get(*a);
                        self.const_of(if w { T::I64 } else { T::I32 }, -1);
                        self.op(if w { 0x85 } else { 0x73 });
                        self.narrow(t);
                    }
                    Un::Clz => {
                        // (Of the value's own width: the `i32`'s count less
                        // the bits above it.)
                        self.get(*a);
                        self.op(if w { 0x79 } else { 0x67 });
                        if !w && t != T::I32 {
                            self.const_of(T::I32, 32 - t.bits() as i64);
                            self.op(0x6b);
                        }
                    }
                    Un::Ctz => {
                        // (No bit set: the width, so a bit is set above it.)
                        self.get(*a);
                        if !w && t != T::I32 {
                            self.const_of(T::I32, 1i64 << t.bits());
                            self.op(0x72);
                        }
                        self.op(if w { 0x7a } else { 0x68 });
                    }
                    Un::Popcnt => {
                        self.get(*a);
                        self.op(if w { 0x7b } else { 0x69 });
                    }
                }
                self.set(*d);
            }
            Inst::Icmp(d, cc, a, b) => self.cmp(*d, *cc, *a, Some(*b), 0),
            Inst::IcmpImm(d, cc, a, c) => self.cmp(*d, *cc, *a, None, *c),
            Inst::Select(d, c, a, b) => {
                self.get(*a);
                self.get(*b);
                self.get(*c);
                if wide(self.ty(*c)) {
                    self.op(0x50);
                    self.op(0x45);
                }
                self.op(0x1b);
                self.set(*d);
            }
            Inst::UExt(d, a) => {
                self.get(*a);
                if wide(self.ty(*d)) && !wide(self.ty(*a)) {
                    self.op(0xad);
                }
                self.set(*d);
            }
            Inst::SExt(d, a) => {
                let (td, ta) = (self.ty(*d), self.ty(*a));
                self.get(*a);
                self.signed(ta);
                if wide(td) && !wide(ta) {
                    self.op(0xac);
                } else {
                    self.narrow(td);
                }
                self.set(*d);
            }
            Inst::Reduce(d, a) => {
                let td = self.ty(*d);
                self.get(*a);
                if wide(self.ty(*a)) && !wide(td) {
                    self.op(0xa7);
                }
                self.narrow(td);
                self.set(*d);
            }
            Inst::Load(d, base, off) => {
                self.addr(*base);
                let (o, al) = match self.ty(*d) {
                    T::I8 => (0x2d, 0),
                    T::I16 => (0x2f, 1),
                    T::I32 => (0x28, 2),
                    _ => (0x29, 3),
                };
                self.op(o);
                self.memarg(al, *off);
                self.set(*d);
            }
            Inst::Store(v, base, off) => {
                self.addr(*base);
                self.get(*v);
                let (o, al) = match self.ty(*v) {
                    T::I8 => (0x3a, 0),
                    T::I16 => (0x3b, 1),
                    T::I32 => (0x36, 2),
                    _ => (0x37, 3),
                };
                self.op(o);
                self.memarg(al, *off);
            }
            Inst::Call(d, sig, f, args) => {
                for a in args {
                    self.get(*a);
                }
                self.addr(*f);
                self.op(0x11);
                // (Type 0 is the run's own.)
                leb_u(&mut self.code, 1 + sig.0 as u64);
                leb_u(&mut self.code, 0);
                self.set(*d);
            }
            Inst::DefVar(var, v) => {
                self.get(*v);
                self.op(0x21);
                leb_u(&mut self.code, self.var_local[var.0 as usize] as u64);
            }
            Inst::UseVar(d, var) => {
                self.op(0x20);
                leb_u(&mut self.code, self.var_local[var.0 as usize] as u64);
                self.set(*d);
            }
        }
    }

    /// To block `b` with `args` for its parameters: the label set and the
    /// loop gone round, from `depth` blocks within it.
    fn go(&mut self, b: Blk, args: &[Val], depth: u32) {
        // (All read before any is set: an argument may be a parameter.)
        for a in args {
            self.get(*a);
        }
        let params = self.w.blocks[b.0 as usize].params.clone();
        for p in params.iter().take(args.len()).rev() {
            self.set(*p);
        }
        self.op(0x41);
        leb_s(&mut self.code, b.0 as i64);
        self.op(0x21);
        leb_u(&mut self.code, self.label as u64);
        self.op(0x0c);
        leb_u(&mut self.code, depth as u64);
    }

    fn func(&mut self) {
        match Shape::of(self.w) {
            Some(shape) => {
                let mut ctx = Vec::new();
                self.tree(&shape, 0, &mut ctx);
                // (Not reached: every way ends in a branch or a return.)
                self.op(0x00);
                self.op(0x0b);
            }
            None => {
                self.by_label = true;
                self.func_by_label()
            }
        }
    }

    /// `b`'s parameters set from `args` (all read before any is set).
    fn pass(&mut self, b: u32, args: &[Val]) {
        for a in args {
            self.get(*a);
        }
        let params = self.w.blocks[b as usize].params.clone();
        for p in params.iter().take(args.len()).rev() {
            self.set(*p);
        }
    }

    /// The label a jump from `src` to `to` branches to, if it is a
    /// branch (back to a loop's head, or out to a block reached by
    /// several); None: `to` is written in place.
    fn label(shape: &Shape, src: u32, to: u32, ctx: &[Ctx]) -> Option<u32> {
        let want = if shape.rpo[to as usize] <= shape.rpo[src as usize] {
            Ctx::Loop(to)
        } else if shape.merge[to as usize] {
            Ctx::Block(to)
        } else {
            return None;
        };
        let at = ctx.iter().rposition(|c| *c == want).expect("its label is around it");
        Some((ctx.len() - 1 - at) as u32)
    }

    /// A jump from `src` to `to`, written: the parameters, then a branch
    /// or `to`'s tree in place.
    fn jump(&mut self, shape: &Shape, src: u32, to: u32, args: &[Val], ctx: &mut Vec<Ctx>) {
        self.pass(to, args);
        match Self::label(shape, src, to, ctx) {
            Some(l) => {
                self.op(0x0c);
                leb_u(&mut self.code, l as u64);
            }
            None => self.tree(shape, to, ctx),
        }
    }

    /// `if` (the condition on the stack) a jump to `to`, and what
    /// follows after its `end`: a `br_if` where nothing is passed and
    /// the jump is a branch.
    fn jump_if(&mut self, shape: &Shape, src: u32, to: u32, args: &[Val], ctx: &mut Vec<Ctx>) {
        if args.is_empty() {
            if let Some(l) = Self::label(shape, src, to, ctx) {
                self.op(0x0d);
                leb_u(&mut self.code, l as u64);
                return;
            }
        }
        self.op(0x04);
        self.op(0x40);
        ctx.push(Ctx::If);
        self.jump(shape, src, to, args, ctx);
        ctx.pop();
        self.op(0x0b);
    }

    /// Block `x` and all it dominates.
    fn tree(&mut self, shape: &Shape, x: u32, ctx: &mut Vec<Ctx>) {
        let head = shape.head[x as usize];
        let at = self.order.len() as u32;
        self.order.push(x);
        if head {
            self.op(0x03);
            self.op(0x40);
            ctx.push(Ctx::Loop(x));
        }
        // The blocks it dominates that several jumps reach: each after a
        // `block`, the later (in reverse postorder) the further out.
        let merges: Vec<u32> = shape.kids[x as usize].iter().copied().filter(|k| shape.merge[*k as usize]).collect();
        for y in merges.iter().rev() {
            self.op(0x02);
            self.op(0x40);
            ctx.push(Ctx::Block(*y));
        }
        let blk = &self.w.blocks[x as usize];
        let insts: Vec<Inst> = blk.insts.iter().map(|(_, i)| i.clone()).collect();
        let term = blk.term.clone().unwrap_or(Term::Trap);
        for i in &insts {
            self.inst(i);
        }
        match term {
            Term::Trap => self.op(0x00),
            Term::Ret(v) => {
                self.get(v);
                self.op(0x0f);
            }
            Term::Jump(b, args) => self.jump(shape, x, b.0, &args, ctx),
            Term::Brif(c, t, ta, f, fa) => {
                // The arm written within the `if` is the smaller (the
                // other follows its `end`, no deeper).
                let small_t = shape.size[t.0 as usize] <= shape.size[f.0 as usize] || Self::label(shape, x, t.0, ctx).is_some();
                let small_t = small_t && !(Self::label(shape, x, f.0, ctx).is_some() && fa.is_empty() && Self::label(shape, x, t.0, ctx).is_none());
                self.get(c);
                if wide(self.ty(c)) {
                    self.op(0x50);
                    self.op(0x45);
                }
                if small_t {
                    self.jump_if(shape, x, t.0, &ta, ctx);
                    self.jump(shape, x, f.0, &fa, ctx);
                } else {
                    self.op(0x45);
                    self.jump_if(shape, x, f.0, &fa, ctx);
                    self.jump(shape, x, t.0, &ta, ctx);
                }
            }
            Term::Switch(v, arms, default) => {
                for (key, b) in &arms {
                    self.get(v);
                    self.const_of(self.ty(v), *key as i64);
                    self.op(if wide(self.ty(v)) { 0x51 } else { 0x46 });
                    self.jump_if(shape, x, b.0, &[], ctx);
                }
                self.jump(shape, x, default.0, &[], ctx);
            }
        }
        for y in &merges {
            self.op(0x0b);
            ctx.pop();
            self.tree(shape, *y, ctx);
        }
        if head {
            self.op(0x0b);
            ctx.pop();
            self.loops.push((at, self.order.len() as u32 - 1));
        }
    }

    /// Any flow at all: every block an arm of one `br_table` in a loop.
    fn func_by_label(&mut self) {
        let n = self.w.blocks.len() as u32;
        // loop; block*n; br_table.
        self.op(0x03);
        self.op(0x40);
        for _ in 0..n {
            self.op(0x02);
            self.op(0x40);
        }
        self.op(0x20);
        leb_u(&mut self.code, self.label as u64);
        self.op(0x0e);
        leb_u(&mut self.code, (n - 1) as u64);
        for k in 0..n {
            leb_u(&mut self.code, k as u64);
        }
        for k in 0..n {
            // The end of block k's block: its code, within the blocks
            // after it and the loop.
            self.op(0x0b);
            let depth = n - 1 - k;
            let blk = &self.w.blocks[k as usize];
            let insts: Vec<Inst> = blk.insts.iter().map(|(_, i)| i.clone()).collect();
            let term = blk.term.clone().unwrap_or(Term::Trap);
            for i in &insts {
                self.inst(i);
            }
            match term {
                Term::Trap => self.op(0x00),
                Term::Jump(b, args) => self.go(b, &args, depth),
                Term::Brif(c, t, ta, f, fa) => {
                    self.get(c);
                    if wide(self.ty(c)) {
                        self.op(0x50);
                        self.op(0x45);
                    }
                    self.op(0x04);
                    self.op(0x40);
                    self.go(t, &ta, depth + 1);
                    self.op(0x0b);
                    self.go(f, &fa, depth);
                }
                Term::Switch(v, arms, default) => {
                    // A chain of tests (the arms are few: a run's entries).
                    for (key, b) in &arms {
                        self.get(v);
                        self.const_of(self.ty(v), *key as i64);
                        self.op(if wide(self.ty(v)) { 0x51 } else { 0x46 });
                        self.op(0x04);
                        self.op(0x40);
                        self.go(*b, &[], depth + 1);
                        self.op(0x0b);
                    }
                    self.go(default, &[], depth);
                }
                Term::Ret(v) => {
                    self.get(v);
                    self.op(0x0f);
                }
            }
        }
        // The loop's end, and the function's (not reached).
        self.op(0x0b);
        self.op(0x00);
        self.op(0x0b);
    }

    fn module(mut self) -> Vec<u8> {
        // Written once to learn the blocks' order and the loops, the
        // locals given by them, then written with those.
        self.func();
        if !self.by_label {
            self.assign(true);
            self.code.clear();
            self.order.clear();
            self.loops.clear();
            self.func();
        }
        let mut out = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        // Types: the run's, then the shims' signatures.
        let mut s = Vec::new();
        leb_u(&mut s, 1 + self.w.sigs.len() as u64);
        s.extend_from_slice(&[0x60, 2, I32, I32, 1, I32]);
        for (ps, r) in &self.w.sigs {
            s.push(0x60);
            leb_u(&mut s, ps.len() as u64);
            for p in ps {
                s.push(vt(*p));
            }
            s.push(1);
            s.push(vt(*r));
        }
        section(&mut out, 1, &s);
        // Imports: the memory and the table.
        let mut s = Vec::new();
        leb_u(&mut s, 2);
        name(&mut s, "env");
        name(&mut s, "memory");
        s.extend_from_slice(&[0x02, 0x00, 0x00]);
        name(&mut s, "env");
        name(&mut s, "table");
        s.extend_from_slice(&[0x01, 0x70, 0x00, 0x00]);
        section(&mut out, 2, &s);
        // One function, exported.
        section(&mut out, 3, &[1, 0]);
        let mut s = Vec::new();
        leb_u(&mut s, 1);
        name(&mut s, "run");
        s.extend_from_slice(&[0x00, 0x00]);
        section(&mut out, 7, &s);
        // Its code: the locals by type, then the body.
        let mut body = Vec::new();
        let groups = (self.n32 > 0) as u64 + (self.n64 > 0) as u64;
        leb_u(&mut body, groups);
        if self.n32 > 0 {
            leb_u(&mut body, self.n32 as u64);
            body.push(I32);
        }
        if self.n64 > 0 {
            leb_u(&mut body, self.n64 as u64);
            body.push(I64);
        }
        body.extend_from_slice(&self.code);
        let mut s = Vec::new();
        leb_u(&mut s, 1);
        leb_u(&mut s, body.len() as u64);
        s.extend_from_slice(&body);
        section(&mut out, 10, &s);
        out
    }
}

impl Back for Wasm {
    fn ptr(&self) -> T {
        T::I32
    }

    fn iconst(&mut self, t: T, c: i64) -> Val {
        let d = self.val(t);
        if let Some(b) = self.cur {
            self.consts.insert(d.0, (b, self.blocks[b as usize].insts.len()));
        }
        self.push(Inst::Const(d, c));
        d
    }
    fn iadd(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Add, a, b)
    }
    fn isub(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Sub, a, b)
    }
    fn imul(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Mul, a, b)
    }
    fn udiv(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::UDiv, a, b)
    }
    fn urem(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::URem, a, b)
    }
    fn sdiv(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::SDiv, a, b)
    }
    fn srem(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::SRem, a, b)
    }
    fn band(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::And, a, b)
    }
    fn bor(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Or, a, b)
    }
    fn bxor(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Xor, a, b)
    }
    fn ishl(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::Shl, a, b)
    }
    fn ushr(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::UShr, a, b)
    }
    fn sshr(&mut self, a: Val, b: Val) -> Val {
        self.bin(Bin::SShr, a, b)
    }
    fn iadd_imm(&mut self, a: Val, c: i64) -> Val {
        self.bin_imm(Bin::Add, a, c)
    }
    fn imul_imm(&mut self, a: Val, c: i64) -> Val {
        self.bin_imm(Bin::Mul, a, c)
    }
    fn ishl_imm(&mut self, a: Val, c: i64) -> Val {
        self.bin_imm(Bin::Shl, a, c)
    }
    fn ushr_imm(&mut self, a: Val, c: i64) -> Val {
        self.bin_imm(Bin::UShr, a, c)
    }
    fn sshr_imm(&mut self, a: Val, c: i64) -> Val {
        self.bin_imm(Bin::SShr, a, c)
    }
    fn ineg(&mut self, a: Val) -> Val {
        self.un(Un::Neg, a)
    }
    fn bnot(&mut self, a: Val) -> Val {
        self.un(Un::Not, a)
    }
    fn clz(&mut self, a: Val) -> Val {
        self.un(Un::Clz, a)
    }
    fn ctz(&mut self, a: Val) -> Val {
        self.un(Un::Ctz, a)
    }
    fn popcnt(&mut self, a: Val) -> Val {
        self.un(Un::Popcnt, a)
    }
    fn icmp(&mut self, cc: Cc, a: Val, b: Val) -> Val {
        let d = self.val(T::I8);
        self.push(Inst::Icmp(d, cc, a, b));
        d
    }
    fn icmp_imm(&mut self, cc: Cc, a: Val, c: i64) -> Val {
        let d = self.val(T::I8);
        self.push(Inst::IcmpImm(d, cc, a, c));
        d
    }
    fn select(&mut self, c: Val, a: Val, b: Val) -> Val {
        let d = self.val(self.tys[a.0 as usize]);
        self.push(Inst::Select(d, c, a, b));
        d
    }
    fn uextend(&mut self, t: T, a: Val) -> Val {
        let d = self.val(t);
        self.push(Inst::UExt(d, a));
        d
    }
    fn sextend(&mut self, t: T, a: Val) -> Val {
        let d = self.val(t);
        self.push(Inst::SExt(d, a));
        d
    }
    fn ireduce(&mut self, t: T, a: Val) -> Val {
        if self.tys[a.0 as usize] == T::I128 {
            self.no("a 128-bit value reduced");
        }
        let d = self.val(t);
        self.push(Inst::Reduce(d, a));
        d
    }
    fn iconcat(&mut self, _lo: Val, _hi: Val) -> Val {
        self.no("two halves made a 128-bit value");
        self.val(T::I128)
    }
    fn ty(&self, v: Val) -> T {
        self.tys[v.0 as usize]
    }
    fn reconst(&mut self, v: Val, _t: T, c: i64) {
        if let Some((b, i)) = self.consts.get(&v.0).copied() {
            if let Some((_, Inst::Const(d, k))) = self.blocks[b as usize].insts.get_mut(i) {
                if *d == v {
                    *k = c;
                }
            }
        }
    }

    fn load(&mut self, t: T, base: Val, off: i32) -> Val {
        let d = self.val(t);
        self.push(Inst::Load(d, base, off));
        d
    }
    fn store(&mut self, v: Val, base: Val, off: i32) {
        if self.tys[v.0 as usize] == T::I128 {
            self.no("a 128-bit value stored");
        }
        self.push(Inst::Store(v, base, off));
    }
    fn sig(&mut self, params: &[T], ret: T) -> Sig {
        let s = (params.to_vec(), ret);
        let i = match self.sigs.iter().position(|x| *x == s) {
            Some(i) => i,
            None => {
                self.sigs.push(s);
                self.sigs.len() - 1
            }
        };
        Sig(i as u32)
    }
    fn call_indirect(&mut self, sig: Sig, f: Val, args: &[Val]) -> Val {
        let ret = self.sigs[sig.0 as usize].1;
        let d = self.val(ret);
        self.push(Inst::Call(d, sig, f, args.to_vec()));
        d
    }
    fn trap(&mut self, _code: u8) {
        self.end(Term::Trap);
    }

    fn create_block(&mut self) -> Blk {
        self.blocks.push(Block::default());
        Blk(self.blocks.len() as u32 - 1)
    }
    fn append_block_param(&mut self, b: Blk, t: T) -> Val {
        let v = self.val(t);
        self.blocks[b.0 as usize].params.push(v);
        v
    }
    fn switch_to_block(&mut self, b: Blk) {
        self.cur = Some(b.0);
    }
    fn seal_block(&mut self, _b: Blk) {}
    fn current_block(&self) -> Option<Blk> {
        self.cur.map(Blk)
    }
    fn set_cold_block(&mut self, b: Blk) {
        self.blocks[b.0 as usize].cold = true;
    }
    fn is_cold(&self, b: Blk) -> bool {
        self.blocks[b.0 as usize].cold
    }
    fn jump(&mut self, b: Blk, args: &[Val]) {
        self.end(Term::Jump(b, args.to_vec()));
    }
    fn brif(&mut self, c: Val, t: Blk, targs: &[Val], f: Blk, fargs: &[Val]) {
        self.end(Term::Brif(c, t, targs.to_vec(), f, fargs.to_vec()));
    }
    fn switch(&mut self, v: Val, arms: &[(u128, Blk)], default: Blk) {
        self.end(Term::Switch(v, arms.to_vec(), default));
    }
    fn ret(&mut self, v: Val) {
        self.end(Term::Ret(v));
    }

    fn declare_var(&mut self, t: T) -> Var {
        if t == T::I128 {
            self.no("a 128-bit variable");
        }
        self.vars.push(t);
        Var(self.vars.len() as u32 - 1)
    }
    fn def_var(&mut self, v: Var, x: Val) {
        self.push(Inst::DefVar(v, x));
    }
    fn use_var(&mut self, v: Var) -> Val {
        let d = self.val(self.vars[v.0 as usize]);
        self.push(Inst::UseVar(d, v));
        d
    }

    fn set_srcloc(&mut self, _loc: u32) {}
    fn num_insts(&self) -> usize {
        self.n_insts
    }
    fn num_blocks(&self) -> usize {
        self.blocks.len()
    }
    fn clean_since(&self, cur: Blk, from: Blk, insts: usize, blocks: usize) -> bool {
        let mine = |b: u32| b == from.0 || b as usize >= blocks;
        // Who jumps where, among the blocks made since.
        let mut preds: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
        for (k, b) in self.blocks.iter().enumerate() {
            let k = k as u32;
            if !mine(k) {
                continue;
            }
            let mut to: Vec<u32> = Vec::new();
            match &b.term {
                Some(Term::Jump(d, _)) => to.push(d.0),
                Some(Term::Brif(_, t, _, f, _)) => to.extend([t.0, f.0]),
                Some(Term::Switch(_, arms, d)) => {
                    to.extend(arms.iter().map(|a| a.1 .0));
                    to.push(d.0);
                }
                _ => {}
            }
            for d in to {
                preds.entry(d).or_default().push(k);
            }
        }
        let mut seen = vec![cur.0];
        let mut work = vec![cur.0];
        while let Some(b) = work.pop() {
            if !mine(b) {
                return false;
            }
            for (n, i) in &self.blocks[b as usize].insts {
                if b == from.0 && *n < insts {
                    continue;
                }
                if matches!(i, Inst::Store(..) | Inst::Call(..)) {
                    return false;
                }
            }
            if b == from.0 {
                continue;
            }
            for p in preds.get(&b).into_iter().flatten() {
                if !seen.contains(p) {
                    seen.push(*p);
                    work.push(*p);
                }
            }
        }
        true
    }
}
