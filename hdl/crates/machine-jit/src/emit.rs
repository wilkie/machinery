//! The emitter: what a generated machine builds a compiled run's host code
//! with, one step at a time.
//!
//! The machine's generated code runs at compile time, with what the step
//! was decoded with (its operands, latches, pc) in hand. A value is either
//! known then ([`V::K`], folded in Rust: no host code) or computed by the
//! host code ([`V::D`]); every operation folds when its inputs are known, so
//! a choice made by an operand or a latch costs the compiled code nothing.
//!
//! Places in the machine are byte offsets with a native type ([`Place`]).
//! Registers are written through to the machine at once (so a Rust call
//! from the compiled code sees them), and what is known of their values is
//! remembered until a call or a join forgets it. Locals live in host
//! registers (Cranelift variables), and are known values while they can be.

/// The emitter's maps: keyed by a field (its offset and type), a host
/// value, a block. Hashed quickly (the keys are small numbers and none is
/// an adversary's; the standard hasher was a tenth of a compile).
#[derive(Clone, Copy, Default)]
pub(crate) struct QuickHash(u64);

impl std::hash::Hasher for QuickHash {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(*b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, x: u8) {
        self.write_u64(x as u64);
    }
    #[inline]
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64);
    }
    #[inline]
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
    #[inline]
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

type HashMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<QuickHash>>;

use crate::back::{types, Back, Blk as Block, Cc as IntCC, Sig as SigRef, Val as Value, Var as Variable, T as Type};

/// A clock the code keeps in coarse units: the machine's time is the u64
/// field at `now` (in fine units), and the code counts ticks of `scale`
/// fine units in a host register (`Em::tick`), put in the field only when
/// the machine must hold it (a call, a way out, a read of the field). A
/// field at `deadline` (a u64 time) is turned into the ticks left before
/// it (`Em::late`), worked out again after each call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub now: usize,
    /// Fine units a tick (below 2^64).
    pub scale: u64,
    pub deadline: Option<usize>,
}

/// A run's clock: its ticks not yet in the field, and the ticks left
/// before the deadline (counted from the field's time; never more than
/// there are).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClockVars {
    pub(crate) c: Clock,
    pub(crate) acc: Variable,
    pub(crate) bud: Variable,
}

impl ClockVars {
    /// Declared and started where the run is entered: no ticks owed, and
    /// the ticks left worked out.
    pub(crate) fn start(b: &mut dyn Back, m: Value, c: Clock) -> ClockVars {
        let acc = b.declare_var(types::I64);
        let bud = b.declare_var(types::I64);
        let z = b.iconst(types::I64, 0);
        b.def_var(acc, z);
        let v = ClockVars { c, acc, bud };
        v.budget(b, m);
        v
    }

    /// The ticks owed, put in the field.
    pub(crate) fn settle(&self, b: &mut dyn Back, m: Value) {
        let a = b.use_var(self.acc);
        let t = if self.c.scale == 1 { a } else { b.imul_imm(a, self.c.scale as i64) };
        let now = b.load(types::I64, m, self.c.now as i32);
        let now = b.iadd(now, t);
        b.store(now, m, self.c.now as i32);
        let z = b.iconst(types::I64, 0);
        b.def_var(self.acc, z);
    }

    /// The ticks left before the deadline, from the field's time: none
    /// when it is reached, else the least that reach it.
    fn budget(&self, b: &mut dyn Back, m: Value) {
        let Some(dl) = self.c.deadline else {
            let x = b.iconst(types::I64, -1);
            b.def_var(self.bud, x);
            return;
        };
        let now = b.load(types::I64, m, self.c.now as i32);
        let d = b.load(types::I64, m, dl as i32);
        let ahead = b.icmp(IntCC::UnsignedGreaterThan, d, now);
        let diff = b.isub(d, now);
        // ceil(diff / scale) = (diff - 1) / scale + 1.
        let q = if self.c.scale == 1 {
            diff
        } else {
            let less = b.iadd_imm(diff, -1);
            let k = b.iconst(types::I64, self.c.scale as i64);
            let q = b.udiv(less, k);
            b.iadd_imm(q, 1)
        };
        let z = b.iconst(types::I64, 0);
        let q = b.select(ahead, q, z);
        b.def_var(self.bud, q);
    }
}

/// A native integer type: what the generated machine stores a value as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum N {
    Bool,
    U8,
    U16,
    U32,
    U64,
    U128,
    I8,
    I16,
    I32,
    I64,
    I128,
}

impl N {
    /// Bits of the native type (a bool is a byte, 0 or 1).
    pub fn width(self) -> u32 {
        match self {
            N::Bool | N::U8 | N::I8 => 8,
            N::U16 | N::I16 => 16,
            N::U32 | N::I32 => 32,
            N::U64 | N::I64 => 64,
            N::U128 | N::I128 => 128,
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, N::I8 | N::I16 | N::I32 | N::I64 | N::I128)
    }
    /// The native type for `bits` bits.
    pub fn of_bits(bits: u32, signed: bool) -> N {
        match (bits, signed) {
            (0..=8, false) => N::U8,
            (9..=16, false) => N::U16,
            (17..=32, false) => N::U32,
            (33..=64, false) => N::U64,
            (_, false) => N::U128,
            (0..=8, true) => N::I8,
            (9..=16, true) => N::I16,
            (17..=32, true) => N::I32,
            (33..=64, true) => N::I64,
            (_, true) => N::I128,
        }
    }
    fn ir(self) -> Type {
        match self.width() {
            8 => types::I8,
            16 => types::I16,
            32 => types::I32,
            64 => types::I64,
            _ => types::I128,
        }
    }
    fn mask(self) -> u128 {
        if self.width() == 128 {
            u128::MAX
        } else {
            (1u128 << self.width()) - 1
        }
    }
    /// `v` (this type's bits) sign- or zero-extended to 128 bits.
    fn widen(self, v: u128) -> i128 {
        let w = self.width();
        if self.signed() && w < 128 {
            ((v << (128 - w)) as i128) >> (128 - w)
        } else {
            v as i128
        }
    }
}

/// A native Rust value's type and bits: what a known value is made from.
pub trait Native: Copy {
    const N: N;
    fn bits(self) -> u128;
}
macro_rules! native {
    ($($t:ty => $n:ident, $u:ty);* $(;)?) => {$(
        impl Native for $t {
            const N: N = N::$n;
            fn bits(self) -> u128 { self as $u as u128 }
        }
    )*};
}
native!(u8 => U8, u8; u16 => U16, u16; u32 => U32, u32; u64 => U64, u64; u128 => U128, u128;
        i8 => I8, u8; i16 => I16, u16; i32 => I32, u32; i64 => I64, u64; i128 => I128, u128);
impl Native for bool {
    const N: N = N::Bool;
    fn bits(self) -> u128 {
        self as u128
    }
}

/// The native type of a field, from a projection to it: `n_of(|m: &M|
/// &m.field)`.
pub fn n_of<M, T: Native>(_: fn(&M) -> &T) -> N {
    T::N
}

/// A known value from a native Rust one.
pub fn k<T: Native>(v: T) -> V {
    V::K(v.bits())
}

/// A value: known at compile time (its bits, zero-extended from its native
/// width), or computed by the compiled code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V {
    K(u128),
    D(Value),
}

impl V {
    pub fn known(self) -> Option<u128> {
        match self {
            V::K(v) => Some(v),
            V::D(_) => None,
        }
    }
}

/// A place in the machine: a field at a byte offset, or bits of one, or a
/// choice among places made by a value.
#[derive(Clone, Debug)]
pub enum Place {
    /// A whole field; a write bumps the epochs in `bump` (see
    /// [`Em::set_epochs`]).
    Mem { off: usize, n: N, bump: u8 },
    /// `width` bits from bit `shift` of a field of type `reg`, read as `n`
    /// (a bool: nonzero; signed: sign-extended).
    Bits { off: usize, reg: N, shift: u32, width: u32, n: N, bump: u8 },
    /// A local.
    Local(Slot),
    /// A field of element `index` of an array of `count` elements of
    /// `stride` bytes at `base`: the field at `off` within it, of type `n`.
    Elem { base: usize, stride: usize, count: usize, off: usize, index: V, n: N, bump: u8 },
    /// The first arm whose patterns match `scrut` (of type `n`).
    Switch { scrut: V, n: N, arms: Vec<(Vec<Pat>, Place)> },
}

/// A pattern of a `match` arm.
#[derive(Clone, Copy, Debug)]
pub enum Pat {
    Any,
    Is(i128),
    Range(i128, i128),
}

/// A local's handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(usize);

#[derive(Clone, Copy, Debug)]
struct SlotState {
    /// Its variable, once it has held a value that is not a known one
    /// (a local that is only ever a constant has none).
    var: Option<Variable>,
    n: N,
    /// Known value; else the variable holds it.
    k: Option<u128>,
}

/// What is known of a register field: its value (a host value defined
/// where it dominates every use), or nothing (load it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    K(u128),
    D(Value),
}

/// An open region: what was known at its start, where its returns go,
/// and what each return left known.
type Region = (State, Block, Vec<Option<(State, Block)>>);

#[derive(Clone)]
struct State {
    slots: Vec<Option<u128>>,
    regs: HashMap<(usize, N), Known>,
    dirty: Vec<(usize, N)>,
    pieces: HashMap<(usize, N), Vec<Piece>>,
}

/// What a way out of the run stores and answers: whether its step is
/// made, the step, and each field owed with what it holds (a constant or
/// a host value, and the bits written into it).
type ExitKey = (bool, usize, Vec<((usize, N), Option<Known>, Vec<Piece>)>);

/// A step past its gate (`Em::step_body_begin`): what was known and owed
/// there, the clock's variables there, where the IR stood, and the block
/// that leaves the run as it stood there (`Em::raise_or`), once one is
/// wanted.
struct Body {
    regs: HashMap<(usize, N), Known>,
    dirty: Vec<(usize, N)>,
    pieces: HashMap<(usize, N), Vec<Piece>>,
    clock: Option<(Value, Value)>,
    block: Block,
    insts: usize,
    blocks: usize,
    stores: Vec<(usize, N, u128)>,
    bail: Option<Block>,
}

/// What a run knows of the machine where it goes round (`Em::loop_back`):
/// the fields it has as host values (not known constants), the bits
/// written into each (`Piece`s' shifts and widths), and those it owes.
#[derive(Clone, Debug, Default)]
pub(crate) struct LoopPlan {
    carried: Vec<(usize, N)>,
    shapes: Vec<Vec<(u32, u32)>>,
    owed: Vec<(usize, N)>,
    /// The constants known going round (and those still owed): the run's
    /// first step is built twice (`Em::peel_first`), and its copy reached
    /// only from the back-edge starts knowing them. Not when the first
    /// step has a loop of its own (its plans go by the order loops are
    /// built in).
    konst: Vec<((usize, N), u128)>,
    konst_owed: Vec<(usize, N)>,
    pub(crate) peel: bool,
}

impl LoopPlan {
    pub(crate) fn is_empty(&self) -> bool {
        self.carried.is_empty()
    }
}

/// What a call leaves of the machine (`Em::call_fx`, `Em::call_touching`).
#[derive(Clone, Copy)]
enum Fx<'s> {
    Keep(&'s [(usize, usize)], &'s [(usize, usize)]),
    Touch(&'s [(usize, usize)]),
}

/// What a loop within a step (`Em::repeat_head`) knows going round: the
/// fields held as host values, passed to its head (`LoopPlan`), and those
/// the same known constant at its head and where it goes round (the
/// decoding each time writes again), known at its head; the owed ones of
/// those.
#[derive(Clone, Debug, Default)]
pub(crate) struct RepeatPlan {
    vals: LoopPlan,
    konst: Vec<((usize, N), u128)>,
    konst_owed: Vec<(usize, N)>,
}

impl RepeatPlan {
    pub(crate) fn is_empty(&self) -> bool {
        self.vals.is_empty() && self.konst.is_empty()
    }
}

/// An open loop within a step: its number (in the build's order), its
/// head, and what was known on entering it (a first build: constants) or
/// what its head takes (a second).
struct RepeatCtx {
    idx: usize,
    head: Block,
    entry_k: HashMap<(usize, N), u128>,
    plan: Option<RepeatPlan>,
}

/// A bit field written into a cached field and not yet put in it: the
/// field is its cached value with these bits replaced (`settle`). A read
/// of the bits gets the value as written; bits written again before the
/// field is needed whole are never put in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    shift: u32,
    width: u32,
    /// The bits' value (masked to `width`, unshifted, of the field's type).
    v: V,
}


/// Binary operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    /// Shifts as Rust's `checked_shl/shr(n).unwrap_or(0 or -1)`.
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// Division and remainder (a zero divisor traps, where Rust panics).
    Div,
    Rem,
}

/// Builds one compiled run (see the module docs).
pub struct Em<'a> {
    /// What a run that only waits is told by (`wait_found`).
    w: Waits,
    pub(crate) b: &'a mut dyn Back,
    pub(crate) m: Value,
    pub(crate) out: Block,
    /// The step being emitted.
    pub(crate) k: usize,
    live: bool,
    /// The call being made is followed by a way out (`call_leaving`).
    leaving: bool,
    slots: Vec<SlotState>,
    regs: HashMap<(usize, N), Known>,
    sigs: HashMap<(usize, bool), SigRef>,
    regions: Vec<Option<Region>>,
    epochs: Option<[usize; 3]>,
    /// Fields that calls change behind the code's back: never remembered.
    volatile: Vec<(usize, usize)>,
    bumped: bool,
    /// Calls emitted that may write the machine's memory (code): see
    /// `code_writes`.
    code_calls: usize,
    /// Inside a trial (`try_inline`): the instruction count past which it
    /// stops emitting.
    trial_limit: Option<usize>,
    trial_over: bool,
    /// Instructions of trials that failed (dead code): not counted against
    /// a trial that contains them.
    wasted: usize,
    /// Whether the last trial of inlining to end came out too big.
    trial_failed: bool,
    /// Fields written but not yet stored.
    dirty: Vec<(usize, N)>,
    /// Constants made (`konst`): not counted as work (`emitted`).
    consts: usize,
    /// A region's return that leaves the run: by region, the slot that
    /// holds the return, the call made first and whether the step was
    /// made (`exit_on_true_return`).
    ret_exits: Vec<Option<(Slot, usize, bool)>>,
    next_ret_exit: Option<(usize, bool)>,
    /// Bit fields written into dirty fields, by field (see `Piece`).
    pieces: HashMap<(usize, N), Vec<Piece>>,
    /// Added to a step's number for the steps made: minus `from`, plus the
    /// run's length for each time it went round (`loop_back`).
    made_base: Variable,
    /// The first step's block and the run's length (`loop_back`).
    pub(crate) first: Option<Block>,
    pub(crate) steps: usize,
    /// Going round: what the first step takes (a second build), and what
    /// a first build saw.
    plan: Option<LoopPlan>,
    seen: Option<LoopPlan>,
    /// The first step's parameters: each carried field, and its bits.
    loop_params: Vec<(Value, Vec<Value>)>,
    /// The pads the switch enters later entries through.
    pub(crate) entry_pads: HashMap<usize, Block>,
    /// Loops within steps: what each takes at its head (a second build),
    /// what each was seen to know (a first), how many so far, the open
    /// ones.
    pub(crate) repeat_plans: Vec<Option<RepeatPlan>>,
    repeat_seen: Vec<Option<RepeatPlan>>,
    repeat_n: usize,
    /// The run's first step has a loop of its own (it is not built twice).
    repeat_in_first: bool,
    repeat_stack: Vec<RepeatCtx>,
    /// Values that are one of two known constants: the condition, the
    /// value when it holds, and when not (`select`). Arithmetic with a
    /// constant goes into both (a time charged one of two ways stays one
    /// of two values through the sums and the comparisons).
    sels: HashMap<Value, (Value, u128, u128)>,
    /// What a condition says of a field: the field, its value when the
    /// condition was made, the constant it was compared with, and whether
    /// the condition holds when they are equal. A branch on it knows the
    /// field on each side (`learn`).
    facts: HashMap<Value, ((usize, N), Value, u128, bool)>,
    /// Fields narrower than their native type (`declare_bits`).
    bits: HashMap<(usize, N), u32>,
    /// Conditions made of two (`and`, `or` of bools): a branch on one
    /// learns of both where it can.
    combos: HashMap<Value, (Op, V, V)>,
    /// The run's clock (`Clock`), when the machine keeps one.
    pub(crate) clock: Option<ClockVars>,
    /// The step past its gate, from where that began (`step_body_begin`).
    body: Option<Body>,
    /// In a step's gate: a call leaves the run as `raise_or` does, where
    /// it may (`gate_calls_leave`).
    gate_leaves: bool,
    /// Fields no one reads after the run is left before they are written
    /// again (`dead_at_exit`): a way out does not store them.
    dead: Vec<usize>,
    /// The ways out of the run made since the step (or its own part)
    /// began, by what each owed: another that owes the same goes the same
    /// way (`exit`).
    exits: Vec<(ExitKey, Block)>,
}

impl<'a> Em<'a> {
    pub(crate) fn new(b: &'a mut dyn Back, m: Value, out: Block, made_base: Variable) -> Self {
        Em { w: Waits::default(), b, m, out, k: 0, live: false, leaving: false, slots: Vec::new(), regs: HashMap::default(), sigs: HashMap::default(), regions: Vec::new(), epochs: None, volatile: Vec::new(), bumped: false, code_calls: 0, trial_limit: None, trial_over: false, wasted: 0, trial_failed: false, dirty: Vec::new(), consts: 0, ret_exits: Vec::new(), next_ret_exit: None, pieces: HashMap::default(), made_base, first: None, steps: 0, plan: None, seen: None, loop_params: Vec::new(), entry_pads: HashMap::default(), repeat_plans: Vec::new(), repeat_seen: Vec::new(), repeat_n: 0, repeat_in_first: false, repeat_stack: Vec::new(), sels: HashMap::default(), facts: HashMap::default(), bits: HashMap::default(), combos: HashMap::default(), clock: None, body: None, gate_leaves: false, dead: Vec::new(), exits: Vec::new() }
    }

    /// Code is being emitted (not after an exit or a return).
    pub fn live(&self) -> bool {
        self.live
    }

    pub(crate) fn begin_step(&mut self, k: usize, block: Block, entry: bool) {
        self.body_end();
        // An entry past the first, which the switch enters through a pad:
        // the step before passes what it knows as host values, the pad
        // loads them.
        if entry && k > 0 {
            if let Some(pad) = self.entry_pads.get(&k).copied() {
                let plan = if self.live { self.loop_seen() } else { LoopPlan::default() };
                let params: Vec<(Value, Vec<Value>)> = plan
                    .carried
                    .iter()
                    .zip(&plan.shapes)
                    .map(|((_, n), sh)| {
                        let b = self.b.append_block_param(block, n.ir());
                        let ps = sh.iter().map(|_| self.b.append_block_param(block, n.ir())).collect();
                        (b, ps)
                    })
                    .collect();
                let limit = self.trial_limit.take();
                if self.live {
                    let args = self.carry_args(&plan.carried, &plan.shapes);
                    self.dirty.retain(|d| !plan.carried.contains(d));
                    self.flush();
                    self.b.jump(block, &args);
                }
                self.b.switch_to_block(pad);
                self.b.seal_block(pad);
                self.live = true;
                self.regs.clear();
                self.pieces.clear();
                self.dirty.clear();
                let args = self.carry_args(&plan.carried, &plan.shapes);
                self.b.jump(block, &args);
                self.trial_limit = limit;
                self.b.switch_to_block(block);
                self.k = k;
                self.b.set_srcloc((k as u32) << 3);
                self.regs.clear();
                self.pieces.clear();
                self.dirty.clear();
                for ((key, (v, bits)), sh) in plan.carried.iter().zip(params).zip(&plan.shapes) {
                    self.regs.insert(*key, Known::D(v));
                    if !sh.is_empty() {
                        let ps = sh.iter().zip(bits).map(|(&(shift, width), b)| Piece { shift, width, v: V::D(b) }).collect();
                        self.pieces.insert(*key, ps);
                    }
                    if plan.owed.contains(key) {
                        self.dirty.push(*key);
                    }
                }
                self.live = true;
                return;
            }
        }
        if self.live {
            if entry {
                self.flush();
            }
            self.b.jump(block, &[]);
        }
        self.b.switch_to_block(block);
        self.k = k;
        self.live = true;
        // The step's code carries its number, for reading dumps and profiles.
        self.b.set_srcloc((k as u32) << 3);
        // Entered from the switch too: nothing is known.
        if entry {
            self.regs.clear();
            self.pieces.clear();
            self.dirty.clear();
            // The first step of a run that goes round: what it takes.
            if k == 0 {
                if let Some(plan) = self.plan.clone() {
                    for ((key, (v, bits)), sh) in plan.carried.iter().zip(self.loop_params.clone()).zip(&plan.shapes) {
                        self.regs.insert(*key, Known::D(v));
                        if !sh.is_empty() {
                            let ps = sh.iter().zip(bits).map(|(&(shift, width), b)| Piece { shift, width, v: V::D(b) }).collect();
                            self.pieces.insert(*key, ps);
                        }
                        if plan.owed.contains(key) {
                            self.dirty.push(*key);
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn finish(&mut self, n: usize) {
        self.body_end();
        if self.live {
            self.drop_dead();
            self.flush();
            let c = self.b.iconst(types::I32, n as i64);
            let bv = self.b.use_var(self.made_base);
                let c = self.b.iadd(c, bv);
            self.clock_leave();
        self.b.jump(self.out, &[c]);
            self.live = false;
        }
    }

    /// The machine pointer.
    fn base(&mut self) -> Value {
        self.m
    }

    fn val(&mut self, v: V, n: N) -> Value {
        match v {
            V::D(x) => x,
            V::K(c) => self.konst(n, c),
        }
    }

    fn konst(&mut self, n: N, c: u128) -> Value {
        let c = c & n.mask();
        if n.width() == 128 {
            self.consts += 3;
            let lo = self.b.iconst(types::I64, c as u64 as i64);
            let hi = self.b.iconst(types::I64, (c >> 64) as u64 as i64);
            self.b.iconcat(lo, hi)
        } else {
            self.consts += 1;
            self.b.iconst(n.ir(), c as u64 as i64)
        }
    }

    // -- the clock ------------------------------------------------------------------

    /// The machine keeps a clock (`Clock`): `tick` counts on it.
    pub fn clocked(&self) -> bool {
        self.clock.is_some()
    }

    /// `t` ticks (a u64) pass.
    pub fn tick(&mut self, t: V) {
        let Some(cv) = self.clock else { return };
        if !self.live || t == V::K(0) {
            return;
        }
        let a = self.b.use_var(cv.acc);
        let x = self.val(t, N::U64);
        let s = self.b.iadd(a, x);
        self.b.def_var(cv.acc, s);
    }

    /// The ticks counted since the field last held the time (a u64).
    pub fn ticks(&mut self) -> V {
        match self.clock {
            Some(cv) if self.live => V::D(self.b.use_var(cv.acc)),
            _ => V::K(0),
        }
    }

    /// Whether the deadline may have come (a bool): never later than it
    /// has, perhaps a tick before (the devices check the time).
    pub fn late(&mut self) -> V {
        match self.clock {
            Some(cv) if self.live => {
                let a = self.b.use_var(cv.acc);
                let d = self.b.use_var(cv.bud);
                V::D(self.b.icmp(IntCC::UnsignedGreaterThanOrEqual, a, d))
            }
            _ => V::K(1),
        }
    }

    /// The ticks owed put in the field (on a way out, or before a call).
    fn clock_settle(&mut self) {
        let Some(cv) = self.clock else { return };
        if !self.live {
            return;
        }
        // What the code wrote to the field goes in first, and is forgotten.
        let n = cv.c.now;
        self.flush_overlapping(n, N::U64, None);
        self.pieces.retain(|(o, m), _| *o + m.width() as usize / 8 <= n || n + 16 <= *o);
        self.regs.retain(|(o, m), _| *o + m.width() as usize / 8 <= n || n + 16 <= *o);
        let m = self.m;
        cv.settle(self.b, m);
    }

    /// A way out: the ticks owed are put in the field where the ways out
    /// meet (`settle_out`, once for them all); here, only what the code
    /// wrote to the field goes in first.
    fn clock_leave(&mut self) {
        let Some(cv) = self.clock else { return };
        if !self.live {
            return;
        }
        let n = cv.c.now;
        self.flush_overlapping(n, N::U64, None);
    }

    /// The ticks left worked out again (after a call: the time and the
    /// deadline may have moved).
    fn clock_budget(&mut self) {
        let Some(cv) = self.clock else { return };
        if !self.live || cv.c.deadline.is_none() {
            return;
        }
        let m = self.m;
        cv.budget(self.b, m);
    }

    /// The time field was moved on by other than ticks (a kernel's
    /// elements' time added to it): the field holds what is owed, and the
    /// ticks left before the deadline are worked out again from it.
    pub fn clock_again(&mut self) {
        self.clock_settle();
        self.clock_budget();
    }

    /// The code reads or writes the bytes at `off` (`len` wide): the field
    /// holds the time first when they meet it (the ticks left counted
    /// from it).
    fn clock_touch(&mut self, off: usize, len: usize) {
        let Some(cv) = self.clock else { return };
        if !self.live || off >= cv.c.now + 16 || cv.c.now >= off + len {
            return;
        }
        let a = self.b.use_var(cv.acc);
        let d = self.b.use_var(cv.bud);
        let more = self.b.icmp(IntCC::UnsignedGreaterThan, d, a);
        let left = self.b.isub(d, a);
        let z = self.b.iconst(types::I64, 0);
        let left = self.b.select(more, left, z);
        self.b.def_var(cv.bud, left);
        self.clock_settle();
    }

    // -- the machine ----------------------------------------------------------------

    /// The field at `off` (no caching: for fields the step's own code does
    /// not write).
    fn load_raw(&mut self, off: usize, n: N) -> V {
        if !self.live {
            return V::K(0);
        }
        self.clock_touch(off, n.width() as usize / 8);
        self.flush_overlapping(off, n, None);
        let m = self.base();
        V::D(self.b.load(n.ir(), m, off as i32))
    }

    /// The `n` at host address `p` (a u64 the code computed): memory
    /// outside the machine, which the emitter does not remember.
    pub fn load_at(&mut self, p: V, n: N) -> V {
        if !self.live {
            return V::K(0);
        }
        if self.w.cold == 0 {
            self.w.mem_reads += 1;
        }
        let a = self.val(p, N::U64);
        V::D(self.b.load(n.ir(), a, 0))
    }

    /// Store `v` (an `n`) at host address `p`.
    pub fn store_at(&mut self, p: V, n: N, v: V) {
        if !self.live {
            return;
        }
        if self.w.cold == 0 {
            self.w.bad.get_or_insert("a store to memory");
        }
        let a = self.val(p, N::U64);
        let x = self.val(v, n);
        self.b.store(x, a, 0);
    }

    /// Store `v` in the field at `off`.
    fn store_raw(&mut self, off: usize, n: N, v: V) {
        if !self.live {
            return;
        }
        self.clock_touch(off, n.width() as usize / 8);
        // The field holds it already.
        if let V::K(c) = v {
            if self.regs.get(&(off, n)) == Some(&Known::K(c & n.mask())) && !self.pieces.contains_key(&(off, n)) {
                return;
            }
        }
        // The whole field is written: its bits written before are not.
        self.pieces.remove(&(off, n));
        // Other fields it overlaps are written first, then forgotten.
        self.flush_overlapping(off, n, Some((off, n)));
        self.regs.retain(|(o, m), _| (*o, *m) == (off, n) || *o + m.width() as usize / 8 <= off || off + n.width() as usize / 8 <= *o);
        // Stored when the machine must hold it (a call, an exit, a join).
        let k = match v {
            V::K(c) => Known::K(c & n.mask()),
            V::D(x) => Known::D(x),
        };
        self.regs.insert((off, n), k);
        if !self.dirty.contains(&(off, n)) {
            self.dirty.push((off, n));
        }
    }

    /// Store every field written since the machine last held it.
    pub fn flush(&mut self) {
        if !self.live {
            self.dirty.clear();
            return;
        }
        // (`MACHINE_JIT_ATTR`: what an exit stores, constants apart.)
        let attr_cold = crate::attr::on() && self.b.current_block().is_some_and(|b| self.b.is_cold(b));
        for (off, n) in std::mem::take(&mut self.dirty) {
            if attr_cold {
                let konst = matches!(self.regs.get(&(off, n)), Some(Known::K(_))) && !self.pieces.contains_key(&(off, n));
                crate::attr::enter_in(if konst { "cold stores of constants" } else { "cold stores of values" }, self.b.num_insts());
            }
            // A field written in bits keeps them, stored (what it is known
            // to be is still so): a branch that stored it and one that owes
            // it meet with the same bits, nothing passed.
            let kept = self.pieces.get(&(off, n)).cloned().zip(self.regs.get(&(off, n)).copied());
            self.settle_why("flush", off, n);
            let x = match self.regs.get(&(off, n)) {
                Some(Known::K(c)) => {
                    let c = *c;
                    self.konst(n, c)
                }
                Some(Known::D(v)) => *v,
                None => {
                    if attr_cold {
                        crate::attr::exit(self.b.num_insts());
                    }
                    continue;
                }
            };
            { let m = self.base(); self.b.store(x, m, off as i32); }
            if let Some((ps, base)) = kept {
                self.pieces.insert((off, n), ps);
                self.regs.insert((off, n), base);
            }
            if attr_cold {
                crate::attr::exit(self.b.num_insts());
            }
        }
    }

    /// Store the written fields overlapping `n` at `off` (but `except`).
    fn flush_overlapping(&mut self, off: usize, n: N, except: Option<(usize, N)>) {
        let w = n.width() as usize / 8;
        let hit: Vec<(usize, N)> = self.dirty.iter().copied().filter(|(o, m)| Some((*o, *m)) != except && off < o + m.width() as usize / 8 && *o < off + w).collect();
        for (o, m) in hit {
            self.settle_why("flush_overlapping", o, m);
            self.dirty.retain(|d| *d != (o, m));
            if let Some(k) = self.regs.get(&(o, m)).copied() {
                let x = match k {
                    Known::K(c) => self.konst(m, c),
                    Known::D(v) => v,
                };
                { let m = self.base(); self.b.store(x, m, o as i32); }
            }
        }
    }

    fn settle_why(&mut self, why: &str, off: usize, n: N) {
        if self.live && self.pieces.contains_key(&(off, n)) && std::env::var_os("MACHINE_JIT_SETTLE").is_some() {
            eprintln!("settle {why} k={} off={off:#x} {:?} cold={}", self.k, n, self.b.current_block().map(|b| self.b.is_cold(b)).unwrap_or(false));
            if std::env::var("MACHINE_JIT_SETTLE").as_deref() == Ok("bt") {
                eprintln!("{}", std::backtrace::Backtrace::force_capture());
            }
        }
        self.settle(off, n);
    }

    /// Put the bit fields written into the field at `off` in it.
    fn settle(&mut self, off: usize, n: N) {
        let Some(ps) = self.pieces.remove(&(off, n)) else { return };
        if !self.live {
            return;
        }
        // Not a trial's to stop: a flush or a join puts the field in, and
        // goes on emitting (the instructions count, after).
        let limit = self.trial_limit.take();
        self.settle_ops(off, n, &ps);
        self.trial_limit = limit;
    }

    fn settle_ops(&mut self, off: usize, n: N, ps: &[Piece]) {
        let base = match self.regs.get(&(off, n)) {
            Some(Known::K(c)) => V::K(*c),
            Some(Known::D(v)) => V::D(*v),
            None => return,
        };
        let mut clear = 0u128;
        let mut set = 0u128;
        for p in ps {
            let m = if p.width >= 128 { u128::MAX } else { (1u128 << p.width) - 1 };
            clear |= m << p.shift;
            if let V::K(c) = p.v {
                set |= (c & m) << p.shift;
            }
        }
        let mut x = self.op(Op::And, base, V::K(!clear & n.mask()), n);
        x = self.op(Op::Or, x, V::K(set & n.mask()), n);
        for p in ps {
            if let V::D(_) = p.v {
                let t = self.op(Op::Shl, p.v, V::K(p.shift as u128), n);
                x = self.op(Op::Or, x, t, n);
            }
        }
        let k = match x {
            V::K(c) => Known::K(c & n.mask()),
            V::D(v) => Known::D(v),
        };
        self.regs.insert((off, n), k);
    }

    /// Settle every field the bytes at `off` (`n` wide) overlap.
    fn settle_overlapping(&mut self, off: usize, n: N) {
        let w = n.width() as usize / 8;
        let hit: Vec<(usize, N)> = self.pieces.keys().copied().filter(|(o, m)| off < o + m.width() as usize / 8 && *o < off + w).collect();
        for (o, m) in hit {
            self.settle_why("overlapping_read", o, m);
        }
    }

    /// Read a place.
    fn read_raw(&mut self, p: &Place) -> V {
        self.trial_check();
        if !self.live {
            return V::K(0);
        }
        match p {
            Place::Mem { off, n, .. } | Place::Bits { off, reg: n, .. } => self.clock_touch(*off, n.width() as usize / 8),
            _ => {}
        }
        if let Place::Mem { off, n, .. } = p {
            if !self.pieces.is_empty() {
                self.settle_overlapping(*off, *n);
            }
        }
        match p {
            Place::Mem { off, n, .. } => match self.regs.get(&(*off, *n)) {
                Some(Known::K(c)) => V::K(*c),
                Some(Known::D(v)) => V::D(*v),
                None => {
                    self.flush_overlapping(*off, *n, None);
                    let m = self.base(); let v = self.b.load(n.ir(), m, *off as i32);
                    self.regs.insert((*off, *n), Known::D(v));
                    V::D(v)
                }
            },
            Place::Bits { off, reg, shift, width, n, .. } => {
                let mask = if *width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
                let lo = *shift;
                let hi = shift + width;
                let ps = self.pieces.get(&(*off, *reg)).cloned().unwrap_or_default();
                let raw = if let Some(p) = ps.iter().find(|p| p.shift == lo && p.width == *width) {
                    // The bits as written.
                    p.v
                } else {
                    if ps.iter().any(|p| p.shift < hi && lo < p.shift + p.width) {
                        self.settle_why("bits_read", *off, *reg);
                    }
                    // Other bits written leave these as the field has them.
                    let whole = match self.regs.get(&(*off, *reg)) {
                        Some(Known::K(c)) if self.pieces.contains_key(&(*off, *reg)) => V::K(*c),
                        Some(Known::D(v)) if self.pieces.contains_key(&(*off, *reg)) => V::D(*v),
                        _ => self.read(&Place::Mem { off: *off, n: *reg, bump: 0 }),
                    };
                    let s = self.op(Op::Shr, whole, V::K(*shift as u128), *reg);
                    self.op(Op::And, s, V::K(mask), *reg)
                };
                match n {
                    N::Bool => self.op(Op::Ne, raw, V::K(0), *reg),
                    _ if n.signed() => {
                        let x = self.cast(raw, *reg, *n);
                        let kk = n.width() - width;
                        let l = self.op(Op::Shl, x, V::K(kk as u128), *n);
                        self.op(Op::Shr, l, V::K(kk as u128), *n)
                    }
                    _ => self.cast(raw, *reg, *n),
                }
            }
            Place::Local(s) => self.get(*s),
            Place::Switch { scrut, n, arms } => self.read_switch(*scrut, *n, arms),
            Place::Elem { base, stride, count, off, index, n, bump } => match index {
                V::K(k) if (*k as usize) < *count => self.read(&Place::Mem { off: base + (*k as usize) * stride + off, n: *n, bump: *bump }),
                V::K(_) => {
                    self.trap();
                    V::K(0)
                }
                V::D(_) => {
                    let a = self.elem_addr(*base, *stride, *count, *off, *index, false);
                    V::D(self.b.load(n.ir(), a, 0))
                }
            },
        }
    }

    fn read_switch(&mut self, scrut: V, n: N, arms: &[(Vec<Pat>, Place)]) -> V {
        let Some(((pats, p), rest)) = arms.split_first() else { return V::K(0) };
        if rest.is_empty() {
            return self.read(p);
        }
        let rn = self.place_n(p);
        let c = self.test(scrut, n, pats);
        let (p, rest) = (p.clone(), rest.to_vec());
        self.if_val(c, rn, |e| e.read(&p), |e| e.read_switch(scrut, n, &rest))
    }

    fn place_n(&self, p: &Place) -> N {
        match p {
            Place::Mem { n, .. } | Place::Bits { n, .. } | Place::Elem { n, .. } => *n,
            Place::Local(s) => self.slots[s.0].n,
            Place::Switch { arms, .. } => arms.first().map(|(_, p)| self.place_n(p)).unwrap_or(N::U8),
        }
    }

    /// Write a place (the value already of the place's type). A write
    /// that bumps epochs bumps them only when the value changes (the
    /// interpreter's assignments do the same).
    fn write_raw(&mut self, p: &Place, v: V) {
        if !self.live {
            return;
        }
        let flags = match p {
            Place::Mem { bump, .. } | Place::Bits { bump, .. } => *bump,
            _ => 0,
        };
        let changed = if flags != 0 && self.epochs.is_some() {
            let old = self.read(p);
            if !self.live {
                return;
            }
            self.op(Op::Ne, old, v, self.place_n(p))
        } else {
            V::K(1)
        };
        match p {
            Place::Mem { off, n, bump } => {
                self.store(*off, *n, v);
                self.bump_if(*bump, changed);
            }
            Place::Bits { off, reg, shift, width, bump, .. } => {
                let mask = if *width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
                let fv = self.cast(v, self.place_n(p), *reg);
                let fv = if self.place_n(p) == N::Bool || self.place_n(p).width() == *width && !self.place_n(p).signed() {
                    // Already in range.
                    fv
                } else {
                    self.op(Op::And, fv, V::K(mask), *reg)
                };
                // The bits wait in a piece: the field gets them when it is
                // needed whole (`settle`).
                let key = (*off, *reg);
                // The field as cached (with its bits waiting), or loaded.
                let whole = match self.regs.get(&key) {
                    Some(Known::K(c)) => V::K(*c),
                    Some(Known::D(v)) => V::D(*v),
                    None => self.read(&Place::Mem { off: *off, n: *reg, bump: 0 }),
                };
                if !self.live {
                    return;
                }
                let lo = *shift;
                let hi = shift + width;
                let mut ps = self.pieces.remove(&key).unwrap_or_default();
                if ps.iter().any(|p| p.shift < hi && lo < p.shift + p.width && !(p.shift == lo && p.width == *width)) {
                    // Overlapping other bits: put those in first.
                    self.pieces.insert(key, ps);
                    self.settle_why("bits_write", key.0, key.1);
                    ps = Vec::new();
                } else {
                    ps.retain(|p| !(p.shift == lo && p.width == *width));
                }
                let base = match self.regs.get(&key) {
                    Some(Known::K(c)) => V::K(*c),
                    Some(Known::D(v)) => V::D(*v),
                    None => whole,
                };
                // As `store` does for the field: overlapping fields written
                // first, then forgotten; the field owed.
                self.flush_overlapping(key.0, key.1, Some(key));
                self.regs.retain(|(o, m), _| (*o, *m) == key || *o + m.width() as usize / 8 <= key.0 || key.0 + key.1.width() as usize / 8 <= *o);
                let k = match base {
                    V::K(c) => Known::K(c),
                    V::D(x) => Known::D(x),
                };
                self.regs.insert(key, k);
                if !self.dirty.contains(&key) {
                    self.dirty.push(key);
                }
                ps.push(Piece { shift: lo, width: *width, v: fv });
                self.pieces.insert(key, ps);
                self.bump_if(*bump, changed);
            }
            Place::Local(s) => self.set(*s, v),
            Place::Switch { scrut, n, arms } => self.write_switch(*scrut, *n, arms, v),
            Place::Elem { base, stride, count, off, index, n, bump } => match index {
                V::K(k) if (*k as usize) < *count => self.write(&Place::Mem { off: base + (*k as usize) * stride + off, n: *n, bump: *bump }, v),
                V::K(_) => self.trap(),
                V::D(_) => {
                    let a = self.elem_addr(*base, *stride, *count, *off, *index, true);
                    let x = self.val(v, *n);
                    self.b.store(x, a, 0);
                    self.bump(*bump);
                }
            },
        }
    }

    fn write_switch(&mut self, scrut: V, n: N, arms: &[(Vec<Pat>, Place)], v: V) {
        let Some(((pats, p), rest)) = arms.split_first() else { return };
        if rest.is_empty() {
            return self.write(p, v);
        }
        let c = self.test(scrut, n, pats);
        let (p, rest) = (p.clone(), rest.to_vec());
        self.if_(c, |e| e.write(&p, v), |e| e.write_switch(scrut, n, &rest, v))
    }

    /// `n` bytes at `off` change behind the code's back (by calls it
    /// declares pure, too): forgotten at every call.
    pub fn set_volatile(&mut self, off: usize, n: usize) {
        if !self.volatile.contains(&(off, n)) {
            self.volatile.push((off, n));
        }
    }

    /// The machine's epochs (u64 fields), which a write to a place bumps
    /// by its flags (1, 2, 4: the first, second, third).
    pub fn set_epochs(&mut self, offs: [usize; 3]) {
        self.epochs = Some(offs);
    }

    /// A trial past its budget emits no more (the rest is dead code).
    fn trial_check(&mut self) {
        if let Some(l) = self.trial_limit {
            if self.live && self.emitted() > l {
                // Dead from here: the block ends, as at any exit.
                self.b.trap(4);
                self.live = false;
                self.trial_over = true;
            }
        }
    }

    /// Instructions emitted that may run (failed trials' are not).
    fn emitted(&self) -> usize {
        // (Constants are not work: an exit's stores of known values make
        // many, on paths that seldom run.)
        self.b.num_insts() - self.wasted - self.consts
    }

    /// The machine's field at `off` holds `v` (a check the code made says
    /// so): remembered, nothing stored. Not when the code has written it
    /// since (its own value is the one to keep).
    pub fn assume(&mut self, off: usize, n: N, v: u128) {
        if !self.live {
            return;
        }
        let w = n.width() as usize / 8;
        // Owed already as `v`: as it is. Owed otherwise (a constant the
        // step before left, going round): stored first, as the machine
        // would hold it had the step before stored it.
        // Owed as anything else (a host value, bits, another shape): left
        // owed, not assumed.
        let owed_k = self.dirty.contains(&(off, n)) && matches!(self.regs.get(&(off, n)), Some(Known::K(_))) && !self.pieces.contains_key(&(off, n));
        if owed_k && self.regs.get(&(off, n)) == Some(&Known::K(v & n.mask())) {
            return;
        }
        if owed_k {
            self.flush_overlapping(off, n, None);
        }
        if self.dirty.iter().any(|(o, m)| off < o + m.width() as usize / 8 && *o < off + w) {
            return;
        }
        self.regs.retain(|(o, m), _| *o + m.width() as usize / 8 <= off || off + w <= *o);
        self.regs.insert((off, n), Known::K(v & n.mask()));
    }

    /// `inline` when it emits at most `budget` host instructions (what is
    /// known folds it: a big fn may be small here), else `fallback`. The
    /// trial is a branch on a constant, set to the fallback when the trial
    /// is too big (it is then never run; a trial stops emitting past its
    /// budget).
    /// `try_inline` for the fn `key` names (any number its own): one whose
    /// trials have always come out too big is not tried (but once in 64
    /// times: what is known may yet fold it). The code is the same either
    /// way; the trial's emitting is what is saved.
    pub fn try_inline_of<T>(&mut self, key: usize, budget: usize, inline: impl FnOnce(&mut Self) -> T, fallback: impl FnOnce(&mut Self) -> T) -> T {
        thread_local! {
            /// Per fn: trials too big, trials kept, trials skipped since the last made.
            static TRIALS: std::cell::RefCell<HashMap<usize, (u32, u32, u32)>> = std::cell::RefCell::new(HashMap::default());
        }
        if !self.live {
            return fallback(self);
        }
        let skip = TRIALS.with(|t| {
            let mut t = t.borrow_mut();
            let e = t.entry(key).or_default();
            if e.0 >= 16 && e.1 == 0 && e.2 < 63 {
                e.2 += 1;
                true
            } else {
                e.2 = 0;
                false
            }
        });
        if skip {
            return fallback(self);
        }
        // (The trial's own outcome: `fallback` runs after it is noted.)
        let mut over = false;
        let r = self.try_inline(budget, inline, |e| {
            over = e.trial_failed;
            fallback(e)
        });
        TRIALS.with(|t| {
            let mut t = t.borrow_mut();
            let e = t.entry(key).or_default();
            if over {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        });
        r
    }

    pub fn try_inline<T>(&mut self, budget: usize, inline: impl FnOnce(&mut Self) -> T, fallback: impl FnOnce(&mut Self) -> T) -> T {
        if !self.live {
            return fallback(self);
        }
        let t = self.b.create_block();
        let f = self.b.create_block();
        let one = self.b.iconst(types::I8, 1);
        self.b.brif(one, t, &[], f, &[]);
        self.b.seal_block(t);
        self.b.seal_block(f);
        let before = self.state();
        let (regions, bumped) = (self.regions.len(), self.bumped);
        self.b.switch_to_block(t);
        let n0 = self.emitted();
        // Nested in another trial: within what is left of its budget too.
        let (outer_limit, outer_over) = (self.trial_limit, self.trial_over);
        let limit = match outer_limit {
            Some(l) => l.min(n0 + budget),
            None => n0 + budget,
        };
        self.trial_limit = Some(limit);
        self.trial_over = false;
        if crate::attr::on() {
            crate::attr::trial_begin(self.b.num_insts());
        }
        let r = inline(self);
        let over = self.trial_over || self.emitted() > limit;
        if crate::attr::on() {
            crate::attr::trial_end(over, self.b.num_insts());
        }
        if std::env::var_os("MACHINE_JIT_TRIALS").is_some() {
            eprintln!("machine-jit: trial of {} instructions (budget {budget}){}", self.emitted() - n0, if over { ", over" } else { "" });
        }
        self.trial_limit = outer_limit;
        self.trial_over = outer_over;
        self.trial_failed = over;
        if !over {
            // Kept: on to a block of its own; the other branch never runs.
            let cont = if self.live {
                let c = self.b.create_block();
                self.b.jump(c, &[]);
                self.b.seal_block(c);
                Some(c)
            } else {
                None
            };
            self.b.switch_to_block(f);
            self.b.trap(4);
            match cont {
                Some(c) => {
                    self.b.switch_to_block(c);
                    self.live = true;
                }
                None => self.live = false,
            }
            return r;
        }
        // Too big: the branch goes to the fallback, and the trial is dead.
        if self.live {
            self.b.trap(4);
        }
        self.wasted += self.emitted() - n0;
        self.b.reconst(one, types::I8, 0);
        self.regions.truncate(regions);
        self.ret_exits.truncate(regions);
        self.restore(&before);
        self.bumped = bumped;
        self.live = true;
        self.b.switch_to_block(f);
        fallback(self)
    }

    /// The code that reaches here stops the host (the interpreter would
    /// panic: `unreachable`, an index out of bounds).
    pub fn trap(&mut self) {
        if !self.live {
            return;
        }
        self.flush();
        self.b.trap(2);
        self.live = false;
    }

    /// The address of an array element's field, after its bounds check;
    /// what the emitter remembers of the array is written first (and, for
    /// a store, forgotten).
    fn elem_addr(&mut self, base: usize, stride: usize, count: usize, off: usize, index: V, write: bool) -> Value {
        let len = stride * count;
        let hit: Vec<(usize, N)> = self.dirty.iter().copied().filter(|(o, _)| *o >= base && *o < base + len).collect();
        if !hit.is_empty() {
            self.flush();
        }
        if write {
            self.regs.retain(|(o, _), _| !(*o >= base && *o < base + len));
        }
        let i = self.val(index, N::U64);
        let ok = self.b.icmp_imm(IntCC::UnsignedLessThan, i, count as i64);
        let in_b = self.b.create_block();
        let out_b = self.b.create_block();
        self.b.brif(ok, in_b, &[], out_b, &[]);
        self.b.seal_block(in_b);
        self.b.seal_block(out_b);
        self.b.switch_to_block(out_b);
        self.b.trap(3);
        self.b.switch_to_block(in_b);
        let scaled = self.b.imul_imm(i, stride as i64);
        let m = self.base();
        let a = self.b.iadd(m, scaled);
        self.b.iadd_imm(a, (base + off) as i64)
    }

    /// How many calls that may write memory have been emitted (code that
    /// can change code), and a write that is known to (`note_code_write`):
    /// a step with none since its start cannot have changed its run's code.
    pub fn code_writes(&self) -> usize {
        self.code_calls
    }

    pub fn note_code_write(&mut self) {
        self.code_calls += 1;
    }

    /// Leave the compiled run whatever `r` (a step's answer from a call:
    /// 1 made, else not made).
    pub fn exit_with(&mut self, r: V) {
        if !self.live {
            return;
        }
        match r {
            V::K(1) => self.exit(true),
            V::K(_) => self.exit(false),
            V::D(rv) => {
                if let Some(b) = self.b.current_block() {
                    self.b.set_cold_block(b);
                }
                self.flush();
                let made = self.b.icmp_imm(IntCC::Equal, rv, 1);
                let made = self.b.uextend(types::I32, made);
                let c = self.b.iconst(types::I32, self.k as i64);
                let c = self.b.iadd(c, made);
                let bv = self.b.use_var(self.made_base);
                let c = self.b.iadd(c, bv);
                self.clock_leave();
        self.b.jump(self.out, &[c]);
                self.live = false;
            }
        }
    }

    /// Whether a write bumped an epoch since the last call.
    pub fn take_bumped(&mut self) -> bool {
        std::mem::take(&mut self.bumped)
    }

    /// Write a whole register some epochs watch part of: epoch `i` bumped
    /// when the bits `masks[i]` change.
    pub fn write_watched(&mut self, p: &Place, v: V, masks: [u128; 3]) {
        if !self.live {
            return;
        }
        let n = self.place_n(p);
        let old = self.read(p);
        if !self.live {
            return;
        }
        self.write(p, v);
        let x = self.op(Op::Xor, old, v, n);
        for (i, m) in masks.iter().enumerate() {
            if *m != 0 {
                let y = self.op(Op::And, x, V::K(*m), n);
                let c = self.op(Op::Ne, y, V::K(0), n);
                self.bump_if(1 << i, c);
            }
        }
    }

    /// The epochs in `flags` bumped when `c` (a bool) holds.
    fn bump_if(&mut self, flags: u8, c: V) {
        match c {
            V::K(0) => {}
            V::K(_) => self.bump(flags),
            V::D(_) => {
                let Some(offs) = self.epochs else { return };
                if flags & 1 != 0 && self.live {
                    self.bumped = true;
                }
                let add = self.cast(c, N::Bool, N::U64);
                for (i, off) in offs.iter().enumerate() {
                    if flags & (1 << i) != 0 {
                        let p = Place::Mem { off: *off, n: N::U64, bump: 0 };
                        let v = self.read(&p);
                        let v = self.op(Op::Add, v, add, N::U64);
                        self.store(*off, N::U64, v);
                    }
                }
            }
        }
    }

    fn bump(&mut self, flags: u8) {
        let Some(offs) = self.epochs else { return };
        if flags & 1 != 0 && self.live {
            self.bumped = true;
        }
        for (i, off) in offs.iter().enumerate() {
            if flags & (1 << i) != 0 {
                let p = Place::Mem { off: *off, n: N::U64, bump: 0 };
                let v = self.read(&p);
                let v = self.op(Op::Add, v, V::K(1), N::U64);
                self.store(*off, N::U64, v);
            }
        }
    }

    /// A choice of places by `scrut` (of type `n`): the place itself when
    /// `scrut` is known.
    pub fn place_switch(&mut self, scrut: V, n: N, arms: Vec<(Vec<Pat>, Place)>) -> Place {
        let mut rest = Vec::new();
        for (pats, p) in arms {
            match self.test(scrut, n, &pats) {
                V::K(0) => continue,
                V::K(_) if rest.is_empty() => return p,
                _ => rest.push((pats, p)),
            }
        }
        if rest.len() == 1 {
            return rest.pop().unwrap().1;
        }
        Place::Switch { scrut, n, arms: rest }
    }

    // -- regions --------------------------------------------------------------------

    /// A body that may `ret` from inside its branches (an inlined fn, an
    /// instruction's semantics): the code after `region_end` follows every
    /// `ret` and the body's end.
    /// The next region begun with `region_begin_ret` (a fn's body): a
    /// return of a known true value calls `call` and leaves the run (`made`
    /// as for `exit`) where it is, instead of joining the other returns. For
    /// a fn whose true result the caller would exit on (the paths that
    /// leave share no stores with the ones that go on).
    pub fn exit_on_true_return(&mut self, call: usize, made: bool) {
        self.next_ret_exit = Some((call, made));
    }

    /// A region whose returns are in `ret` (see `exit_on_true_return`).
    pub fn region_begin_ret(&mut self, ret: Slot) {
        let ex = self.next_ret_exit.take().map(|(c, m)| (ret, c, m));
        self.region_begin();
        if let Some(top) = self.ret_exits.last_mut() {
            *top = ex;
        }
    }

    pub fn region_begin(&mut self) {
        self.next_ret_exit = None;
        self.ret_exits.push(None);
        if !self.live {
            self.regions.push(None);
            return;
        }
        let before = self.state();
        let join = self.b.create_block();
        self.regions.push(Some((before, join, Vec::new())));
    }

    /// Return from the innermost region.
    pub fn ret(&mut self) {
        if !self.live {
            return;
        }
        if let Some(Some((slot, call, made))) = self.ret_exits.last().copied() {
            if matches!(self.get(slot), V::K(v) if v != 0) {
                let _ = self.call_leaving(call, &[], N::U64);
                self.exit(made);
                return;
            }
        }
        let Some(Some((before, join, _))) = self.regions.last() else { return };
        let (before, join) = (before.clone(), *join);
        let st = self.leave(&before, join);
        if let Some(Some((_, _, ends))) = self.regions.last_mut() {
            ends.push(st);
        }
    }

    pub fn region_end(&mut self) {
        self.ret();
        self.ret_exits.pop();
        match self.regions.pop() {
            Some(Some((before, join, ends))) => {
                self.enter(&before, join, &ends);
            }
            _ => self.live = false,
        }
    }

    /// Forget what is known of the machine's fields (after a call that may
    /// have changed them).
    pub fn forget(&mut self) {
        self.flush();
        self.regs.clear();
        self.pieces.clear();
    }

    /// Forget the fields calls change (`set_volatile`).
    fn forget_volatile(&mut self) {
        let vol = self.volatile.clone();
        self.regs.retain(|(o, m), _| !vol.iter().any(|(vo, vl)| *o < vo + vl && *vo < o + m.width() as usize / 8));
    }

    // -- locals ---------------------------------------------------------------------

    /// A new local of type `n`, holding `v`.
    pub fn local(&mut self, n: N, v: V) -> Slot {
        self.slots.push(SlotState { var: None, n, k: Some(0) });
        let s = Slot(self.slots.len() - 1);
        self.set(s, v);
        s
    }

    /// Slot `i`'s variable, declared when first asked for. (Every way to
    /// a read of it passes a definition: a slot is read from its
    /// variable only after a value was put in it on that way, or after a
    /// join that put each way's known value in it.)
    fn var_of(&mut self, i: usize) -> Variable {
        if let Some(v) = self.slots[i].var {
            return v;
        }
        let v = self.b.declare_var(self.slots[i].n.ir());
        self.slots[i].var = Some(v);
        v
    }

    fn get_raw(&mut self, s: Slot) -> V {
        if !self.live {
            return V::K(0);
        }
        let st = self.slots[s.0];
        match st.k {
            Some(c) => V::K(c),
            None => {
                let var = self.var_of(s.0);
                V::D(self.b.use_var(var))
            }
        }
    }

    fn set_raw(&mut self, s: Slot, v: V) {
        if !self.live {
            return;
        }
        let n = self.slots[s.0].n;
        match v {
            V::K(c) => self.slots[s.0].k = Some(c & n.mask()),
            V::D(x) => {
                let var = self.var_of(s.0);
                self.b.def_var(var, x);
                self.slots[s.0].k = None;
            }
        }
    }

    fn state(&self) -> State {
        State { slots: self.slots.iter().map(|s| s.k).collect(), regs: self.regs.clone(), dirty: self.dirty.clone(), pieces: self.pieces.clone() }
    }

    // -- control --------------------------------------------------------------------

    /// `if c { t } else { f }`: one of them when `c` is known.
    fn if_raw(&mut self, c: V, t: impl FnOnce(&mut Self), f: impl FnOnce(&mut Self)) {
        if !self.live {
            return;
        }
        match c {
            V::K(x) => {
                if x != 0 {
                    t(self)
                } else {
                    f(self)
                }
            }
            V::D(cv) => {
                // No flush: each branch keeps the stores it owes, and the
                // join decides (`enter`).
                let tb = self.b.create_block();
                let fb = self.b.create_block();
                self.b.brif(cv, tb, &[], fb, &[]);
                self.b.seal_block(tb);
                self.b.seal_block(fb);
                let before = self.state();
                let join = self.b.create_block();
                self.b.switch_to_block(tb);
                self.learn(c, true);
                t(self);
                let a = self.leave(&before, join);
                self.restore(&before);
                self.live = true;
                self.b.switch_to_block(fb);
                self.learn(c, false);
                f(self);
                let b = self.leave(&before, join);
                self.enter(&before, join, &[a, b]);
            }
        }
    }

    /// `if c { t } else { f }` as a value of type `n`.
    pub fn if_val(&mut self, c: V, n: N, t: impl FnOnce(&mut Self) -> V, f: impl FnOnce(&mut Self) -> V) -> V {
        if !self.live {
            return V::K(0);
        }
        if let V::K(x) = c {
            return if x != 0 { t(self) } else { f(self) };
        }
        let r = self.local(n, V::K(0));
        self.if_(
            c,
            |e| {
                let v = t(e);
                e.set(r, v)
            },
            |e| {
                let v = f(e);
                e.set(r, v)
            },
        );
        self.get(r)
    }

    /// A branch's end: what it leaves known, and a jump to a block of its
    /// own (where the join, knowing whether another branch comes back,
    /// stores what it owes or not, and puts in their variables the known
    /// locals the branches disagree on). None when it left the code.
    fn leave(&mut self, before: &State, _join: Block) -> Option<(State, Block)> {
        if !self.live {
            return None;
        }
        let _ = before;
        let st = self.state();
        let pad = self.b.create_block();
        self.b.jump(pad, &[]);
        self.b.seal_block(pad);
        self.live = false;
        Some((st, pad))
    }

    /// After the branches. One that comes back: it goes on as it was, its
    /// deferred stores still owed (so a branch that raised or exited costs
    /// the other nothing). Several: each stores what it owes, and they meet
    /// at `join`, which keeps what all of them left known.
    fn enter(&mut self, before: &State, join: Block, ends: &[Option<(State, Block)>]) {
        // The pads' stores and values are the branches' to finish: not a
        // trial's to stop (it checks again past the join).
        let limit = self.trial_limit.take();
        self.enter_pads(before, join, ends);
        self.trial_limit = limit;
    }

    fn enter_pads(&mut self, before: &State, join: Block, ends: &[Option<(State, Block)>]) {
        let ends: Vec<&(State, Block)> = ends.iter().flatten().collect();
        self.slots.truncate(before.slots.len());
        match ends.as_slice() {
            [] => {
                self.b.seal_block(join);
                self.live = false;
                return;
            }
            [(st, pad)] => {
                self.b.seal_block(join);
                self.b.switch_to_block(*pad);
                self.restore(st);
                self.slots.truncate(before.slots.len());
                self.live = true;
                return;
            }
            _ => {}
        }
        // The branches left the machine's fields as they found them (what
        // is known, what is owed, the bits written): most do (a value
        // chosen, a flag worked out). Then nothing is stored or passed, and
        // the join knows what was known before: what the general way below
        // would find, without looking.
        let untouched = ends.iter().all(|(st, _)| st.dirty == before.dirty && st.regs == before.regs && st.pieces == before.pieces)
            && before.dirty.iter().all(|k| before.regs.contains_key(k))
            && before.pieces.keys().all(|k| before.dirty.contains(k));
        if untouched {
            let nslots = before.slots.len();
            let differ: Vec<usize> = (0..nslots)
                .filter(|&i| {
                    let first = ends[0].0.slots.get(i).copied().flatten();
                    !ends.iter().all(|(e, _)| e.slots.get(i).copied().flatten() == first)
                })
                .collect();
            for (st, pad) in &ends {
                self.b.switch_to_block(*pad);
                for &i in &differ {
                    if let Some(Some(c)) = st.slots.get(i).copied() {
                        let sv = self.slots[i];
                        let x = self.konst(sv.n, c);
                        let var = self.var_of(i);
                        self.b.def_var(var, x);
                    }
                }
                self.b.jump(join, &[]);
            }
            self.b.seal_block(join);
            self.b.switch_to_block(join);
            self.live = true;
            for i in 0..self.slots.len() {
                let first = ends[0].0.slots[i];
                self.slots[i].k = if ends.iter().all(|(e, _)| e.slots[i] == first) { first } else { None };
            }
            self.regs = before.regs.clone();
            self.dirty = before.dirty.clone();
            self.pieces = before.pieces.clone();
            return;
        }
        // A store some branch owes, where every branch has the same value
        // for the field (owed, or stored already: a branch that called out
        // stored it first), stays owed past the join; each branch stores
        // only the rest. Storing it again later, on a path that had stored
        // it, is harmless.
        let mut common: Vec<(usize, N)> = Vec::new();
        for (st, _) in &ends {
            for key in &st.dirty {
                if common.contains(key) {
                    continue;
                }
                let v = st.regs.get(key);
                let ps = st.pieces.get(key);
                if v.is_some() && ends.iter().all(|(e, _)| e.regs.get(key) == v && e.pieces.get(key) == ps) {
                    common.push(*key);
                }
            }
        }
        // The other owed fields go on owed, their values passed to the join:
        // a branch that does not know one (it called out: the machine holds
        // it) loads it. Fields owed in shapes that overlap are stored
        // instead.
        let overlap = |a: &(usize, N), b: &(usize, N)| a.0 < b.0 + b.1.width() as usize / 8 && b.0 < a.0 + a.1.width() as usize / 8;
        let mut owed: Vec<(usize, N)> = Vec::new();
        for (st, _) in &ends {
            for key in &st.dirty {
                if !owed.contains(key) {
                    owed.push(*key);
                }
            }
        }
        let carried: Vec<(usize, N)> = owed
            .iter()
            .copied()
            .filter(|k| !common.contains(k) && !owed.iter().any(|o| o != k && overlap(o, k)))
            .collect();
        // A carried field's bits written in a branch go on as bits (one
        // value each): the branches that wrote the same bits pass them as
        // they are, the others the bits of the field as they have it.
        // Different bits in different branches: the field, settled.
        let shapes: Vec<Vec<(u32, u32)>> = carried
            .iter()
            .map(|key| {
                let mut shape: Option<Vec<(u32, u32)>> = None;
                for (st, _) in &ends {
                    if let Some(ps) = st.pieces.get(key) {
                        let mut sh: Vec<(u32, u32)> = ps.iter().map(|p| (p.shift, p.width)).collect();
                        sh.sort();
                        match &shape {
                            None => shape = Some(sh),
                            Some(s0) if *s0 == sh => {}
                            Some(_) => return Vec::new(),
                        }
                    }
                }
                shape.unwrap_or_default()
            })
            .collect();
        let params: Vec<(Value, Vec<Value>)> = carried
            .iter()
            .zip(&shapes)
            .map(|((_, n), sh)| {
                let b = self.b.append_block_param(join, n.ir());
                let ps = sh.iter().map(|_| self.b.append_block_param(join, n.ir())).collect();
                (b, ps)
            })
            .collect();
        // The locals from before the branches that they do not all know
        // as the same value: each branch that knows its value puts it in
        // the variable (one that does not left it there). Those all know
        // stay known past the join, their variables unused.
        let nslots = before.slots.len();
        let differ: Vec<usize> = (0..nslots)
            .filter(|&i| {
                let first = ends[0].0.slots.get(i).copied().flatten();
                !ends.iter().all(|(e, _)| e.slots.get(i).copied().flatten() == first)
            })
            .collect();
        for (st, pad) in &ends {
            self.b.switch_to_block(*pad);
            self.restore(st);
            self.live = true;
            for &i in &differ {
                if let Some(Some(c)) = st.slots.get(i).copied() {
                    let sv = self.slots[i];
                    let x = self.konst(sv.n, c);
                    let var = self.var_of(i);
                    self.b.def_var(var, x);
                }
            }
            let args = self.carry_args(&carried, &shapes);
            self.dirty.retain(|d| !common.contains(d) && !carried.contains(d));
            self.flush();
            self.b.jump(join, &args);
        }
        self.b.seal_block(join);
        self.slots.truncate(before.slots.len());
        self.b.switch_to_block(join);
        self.live = true;
        let ends: Vec<&State> = ends.iter().map(|(st, _)| st).collect();
        for i in 0..self.slots.len() {
            let first = ends[0].slots[i];
            self.slots[i].k = if ends.iter().all(|e| e.slots[i] == first) { first } else { None };
        }
        let mut regs = HashMap::default();
        for (key, v) in &ends[0].regs {
            // A field with bits written in a branch is what that branch
            // stored (unless the bits are the same in every branch: below).
            if ends.iter().any(|e| e.pieces.contains_key(key)) {
                continue;
            }
            if ends.iter().all(|e| e.regs.get(key) == Some(v)) {
                // A host value made in one branch does not reach the join.
                let ok = match v {
                    Known::K(_) => true,
                    Known::D(_) => before.regs.get(key) == Some(v),
                };
                if ok {
                    regs.insert(*key, *v);
                }
            }
        }
        // The common stores' values (the same in every branch) are known.
        for key in &common {
            if let Some(v) = ends[0].regs.get(key) {
                regs.insert(*key, *v);
            }
        }
        let mut pieces = HashMap::default();
        for key in &common {
            if let Some(ps) = ends[0].pieces.get(key) {
                pieces.insert(*key, ps.clone());
            }
        }
        // The carried fields: their values as passed, still owed.
        let mut dirty = common;
        for ((key, (p, bits)), sh) in carried.iter().zip(params).zip(&shapes) {
            regs.retain(|k, _| k == key || !overlap(k, key));
            regs.insert(*key, Known::D(p));
            dirty.push(*key);
            if !sh.is_empty() {
                let ps = sh.iter().zip(bits).map(|(&(shift, width), v)| Piece { shift, width, v: V::D(v) }).collect();
                pieces.insert(*key, ps);
            }
        }
        self.regs = regs;
        self.dirty = dirty;
        self.pieces = pieces;
    }

    /// The values of `carried` fields as this path has them, for a block
    /// that takes them (and each field's bits in `shapes`) as parameters:
    /// the bits as written where the path wrote the same, else taken out
    /// of the field; a field it does not know, loaded.
    fn carry_args(&mut self, carried: &[(usize, N)], shapes: &[Vec<(u32, u32)>]) -> Vec<Value> {
        let mut args = Vec::with_capacity(carried.len());
        for (&(off, n), sh) in carried.iter().zip(shapes) {
            let mine: Option<Vec<Piece>> = self.pieces.get(&(off, n)).cloned().and_then(|mut ps| {
                ps.sort_by_key(|p| p.shift);
                (ps.iter().map(|p| (p.shift, p.width)).collect::<Vec<_>>() == *sh).then_some(ps)
            });
            let bits: Vec<V> = match &mine {
                Some(ps) if !sh.is_empty() => {
                    self.pieces.remove(&(off, n));
                    ps.iter().map(|p| p.v).collect()
                }
                _ => {
                    self.settle_why("join", off, n);
                    Vec::new()
                }
            };
            let x = match self.regs.get(&(off, n)).copied() {
                Some(Known::K(c)) => self.konst(n, c),
                Some(Known::D(v)) => v,
                None => {
                    // The machine holds it (no other shape of it owed).
                    self.flush_overlapping(off, n, Some((off, n)));
                    let m = self.base();
                    self.b.load(n.ir(), m, off as i32)
                }
            };
            args.push(x);
            if bits.len() == sh.len() {
                for (b, nb) in bits.into_iter().zip(sh) {
                    let _ = nb;
                    let v = self.val(b, n);
                    args.push(v);
                }
            } else {
                // The field whole: its bits taken out of it.
                for &(shift, width) in sh {
                    let m = if width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
                    let t = self.op(Op::Shr, V::D(x), V::K(shift as u128), n);
                    let t = self.op(Op::And, t, V::K(m), n);
                    let v = self.val(t, n);
                    args.push(v);
                }
            }
        }
        args
    }

    fn restore(&mut self, st: &State) {
        // Locals made since `st` are gone; ones it had that are gone now
        // (released at a join) stay gone.
        self.slots.truncate(st.slots.len());
        for (i, k) in st.slots.iter().enumerate().take(self.slots.len()) {
            self.slots[i].k = *k;
        }
        self.regs = st.regs.clone();
        self.dirty = st.dirty.clone();
        self.pieces = st.pieces.clone();
    }

    /// Where the locals stand: locals made after it are released by
    /// `release` (they are out of scope).
    pub fn mark(&self) -> usize {
        self.slots.len()
    }

    pub fn release(&mut self, mark: usize) {
        self.slots.truncate(mark);
    }

    /// A rare path: when `c` holds, `f`, which may only make calls that
    /// leave the processor's fields alone (the board's, declared volatile,
    /// are forgotten after) and leave the run. The common path keeps what
    /// it knows and the stores it has deferred.
    fn cold_raw(&mut self, c: V, f: impl FnOnce(&mut Self)) {
        if !self.live {
            return;
        }
        match c {
            V::K(0) => {}
            V::K(_) => {
                f(self);
                self.forget_volatile();
            }
            V::D(_) => {
                // A branch like any other: what the rare path's calls
                // change it loads for the join (`enter`), so the common
                // path keeps it, owed, where it is.
                self.if_(c, |e| {
                    let blk = e.b.current_block().expect("in a block");
                    e.b.set_cold_block(blk);
                    f(e)
                }, |_| {});
            }
        }
    }

    /// Leave the compiled run when `c` holds, after `then` (on that path
    /// only); this step counted as made or not.
    pub fn exit_if(&mut self, c: V, made: bool, then: impl FnOnce(&mut Self)) {
        if !self.live {
            return;
        }
        match c {
            V::K(0) => {}
            V::K(_) => {
                then(self);
                self.exit(made);
            }
            V::D(cv) => {
                let eb = self.b.create_block();
                let cb = self.b.create_block();
                self.b.brif(cv, eb, &[], cb, &[]);
                self.b.seal_block(eb);
                self.b.seal_block(cb);
                let before = self.state();
                self.b.switch_to_block(eb);
                self.b.set_cold_block(eb);
                self.learn(c, true);
                then(self);
                self.exit(made);
                self.restore(&before);
                self.b.switch_to_block(cb);
                self.live = true;
                self.learn(c, false);
            }
        }
    }

    /// The way in to the first step of a run built with `plan`: the
    /// fields it takes, loaded.
    /// The run's first step built twice (a second build of a run that goes
    /// round, its plan peeling): at `entry`, from the dispatcher, knowing
    /// nothing; and at `head`, the back-edge's target alone, knowing what
    /// the run knows going round (its host values passed in, its
    /// constants). They meet at `join`: what both leave known (the step's
    /// own constants, owed or not) stays so; the other owed fields are
    /// passed.
    pub(crate) fn peel_first(&mut self, entry: Block, head: Block, join: Block, plan: LoopPlan, emit: &mut dyn FnMut(&mut Self)) {
        self.begin_step(0, entry, true);
        let before = self.state();
        emit(self);
        let a = self.leave(&before, join);
        let params: Vec<(Value, Vec<Value>)> = plan
            .carried
            .iter()
            .zip(&plan.shapes)
            .map(|((_, n), sh)| {
                let b = self.b.append_block_param(head, n.ir());
                let ps = sh.iter().map(|_| self.b.append_block_param(head, n.ir())).collect();
                (b, ps)
            })
            .collect();
        self.b.switch_to_block(head);
        self.k = 0;
        self.b.set_srcloc(0);
        self.live = true;
        self.regs.clear();
        self.pieces.clear();
        self.dirty.clear();
        // (The round begins here: what the way in from the dispatcher
        // read and called is not a round's.)
        self.w = Waits { on: self.w.on, exempt: std::mem::take(&mut self.w.exempt), ..Waits::default() };
        for ((key, (v, bits)), sh) in plan.carried.iter().zip(params).zip(&plan.shapes) {
            self.regs.insert(*key, Known::D(v));
            if !sh.is_empty() {
                let ps = sh.iter().zip(bits).map(|(&(shift, width), b)| Piece { shift, width, v: V::D(b) }).collect();
                self.pieces.insert(*key, ps);
            }
            if plan.owed.contains(key) {
                self.dirty.push(*key);
            }
        }
        for (key, c) in &plan.konst {
            self.regs.insert(*key, Known::K(*c));
            if plan.konst_owed.contains(key) {
                self.dirty.push(*key);
            }
        }
        self.plan = Some(plan);
        emit(self);
        let b = self.leave(&before, join);
        self.enter(&before, join, &[a, b]);
    }

    pub(crate) fn entry_pad(&mut self, pad: Block, first: Block, plan: LoopPlan) {
        self.loop_params = plan
            .carried
            .iter()
            .zip(&plan.shapes)
            .map(|((_, n), sh)| {
                let b = self.b.append_block_param(first, n.ir());
                let ps = sh.iter().map(|_| self.b.append_block_param(first, n.ir())).collect();
                (b, ps)
            })
            .collect();
        self.b.switch_to_block(pad);
        self.b.seal_block(pad);
        self.live = true;
        self.regs.clear();
        self.pieces.clear();
        self.dirty.clear();
        let args = self.carry_args(&plan.carried, &plan.shapes);
        self.b.jump(first, &args);
        self.live = false;
        self.plan = Some(plan);
    }

    /// What is known here, as a plan for going round: the fields held as
    /// host values (known constants are stored, and known again past the
    /// first step's checks), but not two shapes of the same bytes.
    fn loop_seen(&self) -> LoopPlan {
        let overlap = |a: &(usize, N), b: &(usize, N)| a.0 < b.0 + b.1.width() as usize / 8 && b.0 < a.0 + a.1.width() as usize / 8;
        let held: Vec<(usize, N)> = self.regs.iter().filter(|(_, v)| matches!(v, Known::D(_))).map(|(k, _)| *k).collect();
        let mut carried: Vec<(usize, N)> = held.iter().copied().filter(|k| !self.regs.keys().any(|o| o != k && overlap(o, k))).collect();
        carried.sort_by_key(|(o, n)| (*o, n.width(), n.signed()));
        let shapes = carried
            .iter()
            .map(|k| {
                let mut sh: Vec<(u32, u32)> = self.pieces.get(k).map(|ps| ps.iter().map(|p| (p.shift, p.width)).collect()).unwrap_or_default();
                sh.sort();
                sh
            })
            .collect();
        let owed = carried.iter().copied().filter(|k| self.dirty.contains(k)).collect();
        let mut konst: Vec<((usize, N), u128)> = self
            .regs
            .iter()
            .filter_map(|(k, v)| match v {
                Known::K(c) if !self.pieces.contains_key(k) && !self.regs.keys().any(|o| o != k && overlap(o, k)) => Some((*k, *c)),
                _ => None,
            })
            .collect();
        konst.sort_by_key(|((o, n), _)| (*o, n.width(), n.signed()));
        let konst_owed = konst.iter().map(|(k, _)| *k).filter(|k| self.dirty.contains(k)).collect();
        LoopPlan { carried, shapes, owed, konst, konst_owed, peel: !self.repeat_in_first }
    }

    /// What the run knew going round (a first build).
    pub(crate) fn take_seen(&mut self) -> Option<LoopPlan> {
        self.seen.take()
    }

    /// The head of a loop within a step (`repeat_tail` goes back to it). A
    /// first build stores what is owed and knows nothing past it but the
    /// locals; a second (`repeat_plans`) passes the fields the loop holds as
    /// host values to the head and keeps the constants it keeps.
    /// The step's gate is passed: from here it is the instruction's own.
    /// Until something on the way stores to the machine or calls out, the
    /// machine is as it was here but for what the code holds in host
    /// values, so a fault found before then need not be delivered by the
    /// code: the run is left as it stood here, the step not made, and the
    /// interpreter makes the step and finds the fault itself (`raise_or`).
    /// `stores`: what such a leaving stores besides what is owed (the run
    /// is over).
    pub fn step_body_begin(&mut self, stores: &[(usize, N, u128)]) {
        self.body_end();
        if !self.live {
            return;
        }
        let Some(block) = self.b.current_block() else { return };
        let clock = self.clock.map(|cv| (self.b.use_var(cv.acc), self.b.use_var(cv.bud)));
        self.body = Some(Body {
            regs: self.regs.clone(),
            dirty: self.dirty.clone(),
            pieces: self.pieces.clone(),
            clock,
            block,
            insts: self.b.num_insts(),
            blocks: self.b.num_blocks(),
            stores: stores.to_vec(),
            bail: None,
        });
    }

    /// The fields at these offsets are written before they are read by
    /// whatever makes the next step once the run is left (a step's
    /// prologue sets them, in the interpreter and in compiled code alike):
    /// what a way out of the run owes of them is not stored. (A call
    /// within the run is not a way out: it is given them.)
    pub fn dead_at_exit(&mut self, offs: &[usize]) {
        self.dead = offs.to_vec();
    }

    /// What is owed that no one will read is not owed (a way out).
    fn drop_dead(&mut self) {
        if !self.dead.is_empty() {
            let dead = std::mem::take(&mut self.dead);
            self.dirty.retain(|(off, _)| !dead.contains(off));
            self.dead = dead;
        }
    }

    /// Within a step's gate (after `step_body_begin` there): a call the
    /// code would make leaves the run instead, the step not made, where
    /// nothing has been stored or called since. What the gate calls for is
    /// rare (an interrupt to acknowledge and deliver) and the
    /// interpreter's own prologue does it; the code is spared the call and
    /// its way out. Only for a gate whose common way makes no call.
    pub fn gate_calls_leave(&mut self, on: bool) {
        self.gate_leaves = on;
    }

    /// `exit_if`, leaving as `raise_or` does where it may: for a way out
    /// that the interpreter makes the same from where the step began (the
    /// reset line, shut down, halted).
    pub fn exit_if_before(&mut self, c: V, made: bool, then: impl FnOnce(&mut Self)) {
        self.exit_if(c, made, |e| {
            let mut then = Some(then);
            e.raise_or(|e| (then.take().expect("once"))(e));
            // (Left already: `exit_if`'s own leaving emits nothing.)
        });
    }

    /// The step's own part ends: its leaving block has every way in.
    fn body_end(&mut self) {
        self.gate_leaves = false;
        for (_, b) in std::mem::take(&mut self.exits) {
            self.b.seal_block(b);
        }
        if let Some(bail) = self.body.take().and_then(|b| b.bail) {
            self.b.seal_block(bail);
        }
    }

    /// Whether nothing on any way from where the step's own part began to
    /// here stored to memory or called out.
    fn body_clean(&self) -> bool {
        let Some(body) = &self.body else { return false };
        let Some(cur) = self.b.current_block() else { return false };
        self.b.clean_since(cur, body.block, body.insts, body.blocks)
    }

    /// Whether the run may be left here as it stood where the step (or its
    /// own part) began (`MACHINE_JIT_NO_BAIL`: never, to compare).
    fn may_leave(&self) -> bool {
        static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        !*OFF.get_or_init(|| std::env::var_os("MACHINE_JIT_NO_BAIL").is_some()) && self.body_clean()
    }

    /// A fault is found: `raise` delivers it and leaves (as the code would
    /// anywhere), unless the step has done nothing yet that the machine
    /// holds (`step_body_begin`): then the run is left as it stood when
    /// the step's own part began, through one block a step.
    pub fn raise_or(&mut self, raise: impl FnOnce(&mut Self)) {
        if !self.live {
            return;
        }
        if !self.may_leave() {
            return raise(self);
        }
        if let Some(bail) = self.body.as_ref().and_then(|b| b.bail) {
            self.b.jump(bail, &[]);
            self.live = false;
            return;
        }
        let bail = self.b.create_block();
        self.b.jump(bail, &[]);
        let body = self.body.as_mut().expect("clean: there is one");
        body.bail = Some(bail);
        // The leaving block, as the code stood where the step's own part
        // began; then back to what is known here (the way here ends).
        let here = (std::mem::replace(&mut self.regs, body.regs.clone()), std::mem::replace(&mut self.dirty, body.dirty.clone()), std::mem::replace(&mut self.pieces, body.pieces.clone()));
        let (clock, stores) = (body.clock, body.stores.clone());
        self.b.switch_to_block(bail);
        self.b.set_cold_block(bail);
        if let (Some(cv), Some((acc, bud))) = (self.clock, clock) {
            self.b.def_var(cv.acc, acc);
            self.b.def_var(cv.bud, bud);
        }
        for (off, n, v) in stores {
            self.store(off, n, V::K(v));
        }
        self.exit(false);
        (self.regs, self.dirty, self.pieces) = here;
        self.live = false;
    }

    /// The step's code from here is its part `p` (0 its gate and checks, 1
    /// its decode state and fetch, 2 its timing entry and semantics, 3 its
    /// retiring): the code's source location is the step times 8 plus the
    /// part (`MACHINE_JIT_BIN` writes the map: a profile's samples by step
    /// and part).
    pub fn part(&mut self, p: u32) {
        let base = (self.k as u32) << 3 | (p & 7);
        if scopes_on() {
            TAG.with(|t| t.borrow_mut().0 = base);
            self.tag();
        } else {
            self.b.set_srcloc(base);
        }
    }

    /// (`MACHINE_JIT_SCOPES`) The code from here is the step's part and
    /// the innermost scope's: the source location's bits from 12 up are
    /// the scope's number plus one (`scope_names`).
    fn tag(&mut self) {
        let loc = TAG.with(|t| {
            let t = t.borrow();
            t.0 | t.1.last().map_or(0, |s| (s + 1) << 12)
        });
        self.b.set_srcloc(loc);
    }

    /// `MACHINE_JIT_ATTR`: what is emitted from here is `name`'s (a lowered
    /// fn or unit, a step's phase), until `scope_exit`.
    pub fn scope_enter(&mut self, name: &'static str) {
        if crate::attr::on() {
            crate::attr::enter(name, self.b.num_insts());
        }
        if scopes_on() {
            let id = scope_id(name);
            TAG.with(|t| t.borrow_mut().1.push(id));
            self.tag();
        }
    }

    pub fn scope_exit(&mut self) {
        if crate::attr::on() {
            crate::attr::exit(self.b.num_insts());
        }
        if scopes_on() {
            TAG.with(|t| { t.borrow_mut().1.pop(); });
            self.tag();
        }
    }

    /// Every scope left open is closed (a step ended).
    pub fn scope_reset(&mut self) {
        if crate::attr::on() {
            crate::attr::reset(self.b.num_insts());
        }
        if scopes_on() {
            TAG.with(|t| t.borrow_mut().1.clear());
            self.tag();
        }
    }

    /// How many IR instructions the function has so far (for
    /// `MACHINE_JIT_STEPS`: what each step of a run adds).
    pub fn ir_len(&self) -> usize {
        self.b.num_insts()
    }

    pub fn repeat_head(&mut self) -> Option<Block> {
        self.w.bad.get_or_insert("a repeat within a step");
        if !self.live {
            return None;
        }
        let idx = self.repeat_n;
        self.repeat_n += 1;
        if self.k == 0 {
            self.repeat_in_first = true;
        }
        let plan = self.repeat_plans.get(idx).cloned().flatten();
        let limit = self.trial_limit.take();
        let h = self.b.create_block();
        let entry_k: HashMap<(usize, N), u128> = self
            .regs
            .iter()
            .filter_map(|(k, v)| match v {
                Known::K(c) if !self.pieces.contains_key(k) => Some((*k, *c)),
                _ => None,
            })
            .collect();
        let plan = plan.map(|mut p| {
            // The constants this entry has as the first build saw them.
            p.konst.retain(|(k, c)| entry_k.get(k) == Some(c));
            p
        });
        let mut owed_k = Vec::new();
        let mut params: Vec<(Value, Vec<Value>)> = Vec::new();
        match &plan {
            None => {
                self.flush();
                self.regs.clear();
                self.pieces.clear();
            }
            Some(p) => {
                params = p
                    .vals
                    .carried
                    .iter()
                    .zip(&p.vals.shapes)
                    .map(|((_, n), sh)| {
                        let b = self.b.append_block_param(h, n.ir());
                        let ps = sh.iter().map(|_| self.b.append_block_param(h, n.ir())).collect();
                        (b, ps)
                    })
                    .collect();
                // (A field owed on entering stays owed past the head.)
                let entry_owed: Vec<(usize, N)> = p.vals.carried.iter().copied().filter(|k| self.dirty.contains(k)).collect();
                let args = self.carry_args(&p.vals.carried, &p.vals.shapes);
                owed_k = p.konst.iter().map(|(k, _)| *k).filter(|k| self.dirty.contains(k) || p.konst_owed.contains(k)).collect();
                owed_k.extend(entry_owed);
                self.dirty.retain(|d| !p.vals.carried.contains(d) && !p.konst.iter().any(|(k, _)| k == d));
                self.flush();
                self.slot_vars();
                self.b.jump(h, &args);
            }
        }
        if plan.is_none() {
            self.slot_vars();
            self.b.jump(h, &[]);
        }
        self.b.switch_to_block(h);
        self.regs.clear();
        self.pieces.clear();
        self.dirty.clear();
        if let Some(p) = &plan {
            for ((key, (v, bits)), sh) in p.vals.carried.iter().zip(params).zip(&p.vals.shapes) {
                self.regs.insert(*key, Known::D(v));
                if !sh.is_empty() {
                    let ps = sh.iter().zip(bits).map(|(&(shift, width), b)| Piece { shift, width, v: V::D(b) }).collect();
                    self.pieces.insert(*key, ps);
                }
                if p.vals.owed.contains(key) {
                    self.dirty.push(*key);
                }
            }
            for (k, c) in &p.konst {
                self.regs.insert(*k, Known::K(*c));
            }
            for k in owed_k {
                if !self.dirty.contains(&k) {
                    self.dirty.push(k);
                }
            }
        }
        self.trial_limit = limit;
        self.repeat_stack.push(RepeatCtx { idx, head: h, entry_k, plan });
        Some(h)
    }

    /// The locals' known values put in their variables (a loop's head:
    /// they may change going round), and forgotten.
    fn slot_vars(&mut self) {
        for i in 0..self.slots.len() {
            let s = self.slots[i];
            if let Some(c) = s.k {
                let x = self.konst(s.n, c);
                let var = self.var_of(i);
                self.b.def_var(var, x);
                self.slots[i].k = None;
            }
        }
    }

    /// Back to `head` (`repeat_head`) while `c` holds, each time round one
    /// more step made (the instruction ran again); else on.
    pub fn repeat_tail(&mut self, head: Option<Block>, c: V) {
        let Some(head) = head else { return };
        let Some(ctx) = self.repeat_stack.pop() else { return };
        debug_assert_eq!(ctx.head, head);
        if self.live {
            // A first build: what is known going round.
            if ctx.plan.is_none() {
                let vals = self.loop_seen();
                let konst: Vec<((usize, N), u128)> = ctx
                    .entry_k
                    .iter()
                    .filter(|(k, c)| self.regs.get(k) == Some(&Known::K(**c)) && !self.pieces.contains_key(k) && !vals.carried.contains(k))
                    .map(|(k, c)| (*k, *c))
                    .collect();
                let konst_owed = konst.iter().map(|(k, _)| *k).filter(|k| self.dirty.contains(k)).collect();
                if self.repeat_seen.len() <= ctx.idx {
                    self.repeat_seen.resize(ctx.idx + 1, None);
                }
                self.repeat_seen[ctx.idx] = Some(RepeatPlan { vals, konst, konst_owed });
            }
            // A second: it goes round only when the constants it keeps hold.
            // A constant the plan keeps that this build does not know here
            // (a call on the way forgot it, say, that the first build did
            // not make): asked of the machine, and the loop goes round
            // while it is so. One known to be another, or held in pieces:
            // no loop.
            let mut ask: Vec<((usize, N), u128)> = Vec::new();
            let holds = match &ctx.plan {
                Some(p) => p.konst.iter().all(|(k, c)| {
                    if self.pieces.contains_key(k) {
                        return false;
                    }
                    match self.regs.get(k) {
                        Some(Known::K(x)) => x == c,
                        _ => {
                            ask.push((*k, *c));
                            true
                        }
                    }
                }),
                None => true,
            };
            if !holds {
                ask.clear();
            }
            // (`MACHINE_JIT_STATS`: a loop not made says which constant.)
            if !holds && std::env::var_os("MACHINE_JIT_STATS").is_some() {
                if let Some(p) = &ctx.plan {
                    for (k, c) in &p.konst {
                        let now = self.regs.get(k).copied();
                        if now != Some(Known::K(*c)) || self.pieces.contains_key(k) {
                            eprintln!("machine-jit: a repeat's loop not made: the field at {} ({} bits) was {c:#x} going round, and is {now:?} (in pieces: {})", k.0, k.1.width(), self.pieces.contains_key(k));
                        }
                    }
                }
            }
            let cv = match c {
                _ if !holds => None,
                V::K(0) => None,
                V::K(_) => Some(self.konst(N::Bool, 1)),
                V::D(v) => Some(v),
            };
            if let Some(mut cv) = cv {
                for (k, c) in &ask {
                    // (What is owed of it is stored: the head has it as
                    // the plan does.)
                    if self.dirty.contains(k) {
                        self.flush_overlapping(k.0, k.1, None);
                    }
                    let v = match self.regs.get(k) {
                        Some(Known::D(v)) => *v,
                        _ => {
                            let x = self.load(k.0, k.1);
                            self.val(x, k.1)
                        }
                    };
                    let kv = self.konst(k.1, *c);
                    let eq = self.b.icmp(IntCC::Equal, v, kv);
                    cv = self.b.band(cv, eq);
                }
                let lb = self.b.create_block();
                let cont = self.b.create_block();
                self.b.brif(cv, lb, &[], cont, &[]);
                self.b.seal_block(lb);
                self.b.seal_block(cont);
                let before = self.state();
                self.b.switch_to_block(lb);
                for (k, c) in &ask {
                    self.regs.insert(*k, Known::K(*c));
                }
                let limit = self.trial_limit.take();
                let args = match &ctx.plan {
                    Some(p) => {
                        let args = self.carry_args(&p.vals.carried, &p.vals.shapes);
                        self.dirty.retain(|d| !p.vals.carried.contains(d) && !p.konst.iter().any(|(k, _)| k == d));
                        args
                    }
                    None => Vec::new(),
                };
                self.flush();
                self.trial_limit = limit;
                for i in 0..self.slots.len() {
                    let s = self.slots[i];
                    if let Some(k) = s.k {
                        let x = self.konst(s.n, k);
                        let var = self.var_of(i);
                        self.b.def_var(var, x);
                    }
                }
                let bv = self.b.use_var(self.made_base);
                let nb = self.b.iadd_imm(bv, 1);
                self.b.def_var(self.made_base, nb);
                self.b.jump(head, &args);
                self.restore(&before);
                self.b.switch_to_block(cont);
                self.live = true;
            }
        }
        self.b.seal_block(head);
    }

    /// What the loops within steps knew going round (a first build).
    pub(crate) fn take_repeat_seen(&mut self) -> Vec<Option<RepeatPlan>> {
        std::mem::take(&mut self.repeat_seen)
    }

    /// The run's length.
    pub fn steps(&self) -> usize {
        self.steps
    }

    /// `n` (a u32) more steps made within this one (a repeated
    /// instruction's elements run as a block).
    pub fn add_made(&mut self, n: V) {
        if !self.live {
            return;
        }
        let x = self.val(n, N::U32);
        let bv = self.b.use_var(self.made_base);
        let nb = self.b.iadd(bv, x);
        self.b.def_var(self.made_base, nb);
    }

    /// The steps made, this step's included (a u32).
    pub fn made_through(&mut self) -> V {
        if !self.live {
            return V::K(0);
        }
        let bv = self.b.use_var(self.made_base);
        V::D(self.b.iadd_imm(bv, self.k as i64 + 1))
    }

    /// When `c` holds, `then`, and the run again from its first step (the
    /// machine's fields stored, as on entering it); else on. For a run whose
    /// end leads back to its start, where the caller would enter it again.
    fn loop_back_raw(&mut self, c: V, then: impl FnOnce(&mut Self)) {
        if !self.live {
            return;
        }
        let Some(first) = self.first else { return };
        let cv = match c {
            V::K(0) => return,
            V::K(_) => self.konst(N::Bool, 1),
            V::D(v) => v,
        };
        let lb = self.b.create_block();
        let cont = self.b.create_block();
        self.b.brif(cv, lb, &[], cont, &[]);
        self.b.seal_block(lb);
        self.b.seal_block(cont);
        let before = self.state();
        self.b.switch_to_block(lb);
        then(self);
        let limit = self.trial_limit.take();
        let args = match self.plan.clone() {
            // Built to go round: the first step takes what is known (and,
            // built twice, the constants: here as there, else it stops).
            Some(plan) => {
                if plan.peel && !plan.konst.iter().all(|(k, c)| self.regs.get(k) == Some(&Known::K(*c)) && !self.pieces.contains_key(k)) {
                    self.trial_limit = limit;
                    self.exit(true);
                    self.restore(&before);
                    self.b.switch_to_block(cont);
                    self.live = true;
                    return;
                }
                let args = self.carry_args(&plan.carried, &plan.shapes);
                self.dirty.retain(|d| !(plan.carried.contains(d) || (plan.peel && plan.konst_owed.contains(d))));
                args
            }
            None => {
                if self.seen.is_none() {
                    self.seen = Some(self.loop_seen());
                }
                Vec::new()
            }
        };
        self.flush();
        self.trial_limit = limit;
        let bv = self.b.use_var(self.made_base);
        let nb = self.b.iadd_imm(bv, self.steps as i64);
        self.b.def_var(self.made_base, nb);
        self.b.jump(first, &args);
        self.restore(&before);
        self.b.switch_to_block(cont);
        self.live = true;
    }

    /// Leave the compiled run here.
    pub fn exit(&mut self, made: bool) {
        if !self.live {
            return;
        }
        self.drop_dead();
        // Ways out that owe the same fields the same values store them
        // once: the first makes the block, the others jump to it. (A host
        // value both owe is defined before both, so before the block; the
        // clock's ticks and the steps made are variables.)
        static APART: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*APART.get_or_init(|| std::env::var_os("MACHINE_JIT_NO_BAIL").is_some()) {
            let mut owed: Vec<((usize, N), Option<Known>, Vec<Piece>)> =
                self.dirty.iter().map(|d| (*d, self.regs.get(d).copied(), self.pieces.get(d).cloned().unwrap_or_default())).collect();
            owed.sort_by_key(|o| (o.0 .0, o.0 .1.width()));
            let key: ExitKey = (made, self.k, owed);
            if let Some((_, blk)) = self.exits.iter().find(|x| x.0 == key) {
                self.b.jump(*blk, &[]);
                self.live = false;
                return;
            }
            let blk = self.b.create_block();
            self.b.jump(blk, &[]);
            self.b.switch_to_block(blk);
            self.exits.push((key, blk));
        }
        // A way out of the run: rare (`sink`).
        if let Some(b) = self.b.current_block() {
            self.b.set_cold_block(b);
        }
        self.flush();
        let c = self.b.iconst(types::I32, self.k as i64 + made as i64);
        let bv = self.b.use_var(self.made_base);
                let c = self.b.iadd(c, bv);
        self.clock_leave();
        self.b.jump(self.out, &[c]);
        self.live = false;
    }

    /// Leave when a step's answer `r` (a u32 from a call: 0 go on, 1 made
    /// and stop, 2 not made) says so.
    pub fn exit_on(&mut self, r: V) {
        if !self.live {
            return;
        }
        if self.w.cold == 0 && self.w.of(r).is_some() {
            self.w.bad.get_or_insert("a way out by the value read");
        }
        match r {
            V::K(0) => {}
            V::K(1) => self.exit(true),
            V::K(_) => self.exit(false),
            V::D(rv) => {
                let eb = self.b.create_block();
                let cb = self.b.create_block();
                self.b.brif(rv, eb, &[], cb, &[]);
                self.b.seal_block(eb);
                self.b.seal_block(cb);
                self.b.switch_to_block(eb);
                self.b.set_cold_block(eb);
                // (What the flush settles is this path's: the other goes on
                // as it was.)
                let before = self.state();
                self.flush();
                self.restore(&before);
                let made = self.b.icmp_imm(IntCC::Equal, rv, 1);
                let made = self.b.uextend(types::I32, made);
                let c = self.b.iconst(types::I32, self.k as i64);
                let c = self.b.iadd(c, made);
                let bv = self.b.use_var(self.made_base);
                let c = self.b.iadd(c, bv);
                self.clock_leave();
        self.b.jump(self.out, &[c]);
                self.b.switch_to_block(cb);
            }
        }
    }

    /// Call `f`, an `extern "C" fn(machine, u64...) -> u64`, with `args`
    /// (each as its bits); its answer as `ret`. What is known of the
    /// machine is forgotten unless `pure` (it changes no field the code
    /// reads).
    pub fn call(&mut self, f: usize, args: &[(V, N)], ret: N, pure: bool) -> V {
        self.call_with(f, args, ret, pure, None)
    }

    /// A call the code leaves the run right after (`exit`): the ticks left
    /// are not worked out again (no one reads them).
    pub fn call_leaving(&mut self, f: usize, args: &[(V, N)], ret: N) -> V {
        self.leaving = true;
        let r = self.call_with(f, args, ret, false, None);
        self.leaving = false;
        r
    }

    /// A call that may change the machine (not pure) but leaves the bytes
    /// in `kept` alone (neither reads nor writes them) and only reads those
    /// in `read`: what the code owes in `kept` stays owed (in host values),
    /// what it knows of `kept` and `read` stays known. (A fault the callee
    /// raises is not delivered by the call: what reads all the machine is
    /// called after the code stores what it owes.)
    pub fn call_fx(&mut self, f: usize, args: &[(V, N)], ret: N, kept: &[(usize, usize)], read: &[(usize, usize)]) -> V {
        self.call_with(f, args, ret, false, Some(Fx::Keep(kept, read)))
    }

    /// A call that reads and writes only the bytes in `touched` (and the
    /// volatile fields): those are stored first and forgotten after; the
    /// rest stays owed and known (a bus access's shim: the access count,
    /// the cycles, the bus).
    pub fn call_touching(&mut self, f: usize, args: &[(V, N)], ret: N, touched: &[(usize, usize)]) -> V {
        self.call_with(f, args, ret, false, Some(Fx::Touch(touched)))
    }

    /// A call that reads and writes none of the processor's fields that a
    /// step's prologue sets (`dead_at_exit`) and changes nothing the code
    /// knows but the volatile fields (the devices caught up, the run's code
    /// checked): everything else owed is stored, those stay owed (a way
    /// out drops them; a call that may read them stores them).
    pub fn call_aside(&mut self, f: usize, args: &[(V, N)], ret: N) -> V {
        let kept = std::mem::take(&mut self.dirty);
        let (aside, owed): (Vec<(usize, N)>, Vec<(usize, N)>) = kept.into_iter().partition(|(off, _)| self.dead.contains(off));
        self.dirty = owed;
        let r = self.call_with(f, args, ret, true, None);
        if self.live {
            for d in aside {
                if !self.dirty.contains(&d) {
                    self.dirty.push(d);
                }
            }
        }
        r
    }

    /// `call_touching`, for a call that writes no memory (a bus read):
    /// the run's code is not checked after it.
    pub fn call_reading(&mut self, f: usize, args: &[(V, N)], ret: N, touched: &[(usize, usize)]) -> V {
        self.call_with(f, args, ret, true, Some(Fx::Touch(touched)))
    }

    fn call_with(&mut self, f: usize, args: &[(V, N)], ret: N, pure: bool, fx: Option<Fx>) -> V {
        if !self.live {
            return V::K(0);
        }
        if self.w.cold == 0 {
            self.w.calls += 1;
            self.w.called.push(f);
        }
        if self.gate_leaves && self.may_leave() {
            self.raise_or(|_| unreachable!("clean: it leaves"));
            return V::K(0);
        }
        let sig = match self.sigs.get(&(args.len(), true)) {
            Some(s) => *s,
            None => {
                let mut ps = vec![self.b.ptr()];
                ps.extend(args.iter().map(|_| types::I64));
                let r = self.b.sig(&ps, types::I64);
                self.sigs.insert((args.len(), true), r);
                r
            }
        };
        let mut a = vec![self.base()];
        for (v, n) in args {
            let x = self.val(*v, *n);
            let x = match n.width() {
                64 => x,
                128 => self.b.ireduce(types::I64, x),
                _ => self.b.uextend(types::I64, x),
            };
            a.push(x);
        }
        // The machine holds the time (the call may read it or move it).
        self.clock_settle();
        // The machine holds what the code wrote before the call sees it
        // (all of it, but what the call leaves alone).
        let within = |set: &[(usize, usize)], (o, n): (usize, N)| set.iter().any(|(so, sl)| o >= *so && o + n.width() as usize / 8 <= so + sl);
        let meets = |set: &[(usize, usize)], (o, n): (usize, N)| set.iter().any(|(so, sl)| o < so + sl && *so < o + n.width() as usize / 8);
        let vol = self.volatile.clone();
        match fx {
            None => self.flush(),
            Some(Fx::Touch(touched)) => {
                let limit = self.trial_limit.take();
                let hit: Vec<(usize, N)> = self.dirty.iter().copied().filter(|k| meets(touched, *k) || meets(&vol, *k)).collect();
                for (o, m) in hit {
                    self.flush_overlapping(o, m, None);
                }
                self.trial_limit = limit;
            }
            Some(Fx::Keep(kept, _)) => {
                let limit = self.trial_limit.take();
                let hit: Vec<(usize, N)> = self.dirty.iter().copied().filter(|k| !within(kept, *k)).collect();
                for (o, m) in hit {
                    self.flush_overlapping(o, m, None);
                    // (flush_overlapping stores the fields over these bytes.)
                }
                self.trial_limit = limit;
            }
        }
        if !pure {
            self.code_calls += 1;
        }
        let pt = self.b.ptr();
        let fp = self.b.iconst(pt, f as i64);
        let r = self.b.call_indirect(sig, fp, &a);
        match fx {
            Some(Fx::Touch(touched)) => {
                self.regs.retain(|k, _| !meets(touched, *k));
                self.forget_volatile();
            }
            _ if pure => self.forget_volatile(),
            None => {
                self.regs.clear();
                self.pieces.clear();
            }
            Some(Fx::Keep(kept, read)) => {
                self.regs.retain(|k, _| within(kept, *k) || within(read, *k));
                self.pieces.retain(|k, _| within(kept, *k));
                self.forget_volatile();
            }
        }
        if !self.leaving {
            self.clock_budget();
        }
        let r = match ret.width() {
            64 => r,
            128 => self.b.uextend(types::I128, r),
            _ => self.b.ireduce(ret.ir(), r),
        };
        V::D(r)
    }

    // -- values ---------------------------------------------------------------------

    /// `a op b`, both of type `n` (a shift's amount of any type); a
    /// comparison's result is a bool.
    fn op_raw(&mut self, op: Op, a: V, b: V, n: N) -> V {
        let v = self.op_inner(op, a, b, n);
        // (A new value only: an identity hands back an operand.)
        if let (Op::And | Op::Or, N::Bool, V::D(r)) = (op, n, v) {
            if V::D(r) != a && V::D(r) != b {
                self.combos.insert(r, (op, a, b));
            }
        }
        if let (Op::Eq | Op::Ne, V::D(r)) = (op, v) {
            let (x, k) = match (a, b) {
                (V::D(x), V::K(k)) | (V::K(k), V::D(x)) => (Some(x), k),
                _ => (None, 0),
            };
            if let Some(x) = x {
                if let Some(key) = self.regs.iter().find(|(_, v)| **v == Known::D(x)).map(|(k, _)| *k) {
                    self.facts.insert(r, (key, x, k & key.1.mask(), op == Op::Eq));
                }
            }
        }
        v
    }

    /// The field at `off` holds at most `bits` bits (a register declared
    /// narrower than its native type): a condition that it is not one
    /// value says it is the other, for one bit.
    pub fn declare_bits(&mut self, off: usize, n: N, bits: u32) {
        self.bits.insert((off, n), bits);
    }

    /// On the side of a branch where `c` is `holds`: what it says of a
    /// field, known (when the field still holds the value compared).
    fn learn(&mut self, c: V, holds: bool) {
        let V::D(cv) = c else { return };
        // Both true where `and` holds; both false where `or` does not.
        if let Some((op, a, b)) = self.combos.get(&cv).copied() {
            if (op == Op::And) == holds {
                self.learn(a, holds);
                self.learn(b, holds);
            }
            return;
        }
        let Some((key, x, k, eq)) = self.facts.get(&cv).copied() else {
            // A bool field as the condition itself.
            if let Some(key) = self.regs.iter().find(|(k, v)| k.1 == N::Bool && **v == Known::D(cv)).map(|(k, _)| *k) {
                if !self.pieces.contains_key(&key) {
                    self.regs.insert(key, Known::K(holds as u128));
                }
            }
            return;
        };
        if self.regs.get(&key) != Some(&Known::D(x)) || self.pieces.contains_key(&key) {
            return;
        }
        if eq == holds {
            self.regs.insert(key, Known::K(k));
        } else if self.bits.get(&key) == Some(&1) && k <= 1 {
            self.regs.insert(key, Known::K(1 - k));
        }
    }

    fn op_inner(&mut self, op: Op, a: V, b: V, n: N) -> V {
        self.trial_check();
        if !self.live {
            return V::K(0);
        }
        if let (V::K(x), V::K(y)) = (a, b) {
            // A known zero divisor: the code that reaches it traps.
            if matches!(op, Op::Div | Op::Rem) && y & n.mask() == 0 {
                self.trap();
                return V::K(0);
            }
            return V::K(fold(op, x, y, n));
        }
        // Identities that keep a value known.
        match (op, a, b) {
            (Op::And, V::K(0), _) | (Op::And, _, V::K(0)) => return V::K(0),
            (Op::And, x, V::K(m)) | (Op::And, V::K(m), x) if m & n.mask() == n.mask() => return x,
            (Op::Or | Op::Xor | Op::Add | Op::Sub, x, V::K(0)) => return x,
            (Op::Or | Op::Xor | Op::Add, V::K(0), x) => return x,
            (Op::Shl | Op::Shr, x, V::K(0)) => return x,
            _ => {}
        }
        // One of two constants with a constant (or two, chosen alike): one of
        // two results.
        if !matches!(op, Op::Div | Op::Rem) {
            let arms = match (self.sel_of(a), self.sel_of(b), a, b) {
                (Some((c, x0, x1)), None, _, V::K(k)) => Some((c, fold(op, x0, k, n), fold(op, x1, k, n))),
                (None, Some((c, y0, y1)), V::K(k), _) => Some((c, fold(op, k, y0, n), fold(op, k, y1, n))),
                (Some((c, x0, x1)), Some((c2, y0, y1)), _, _) if c == c2 => Some((c, fold(op, x0, y0, n), fold(op, x1, y1, n))),
                _ => None,
            };
            if let Some((c, r0, r1)) = arms {
                let rn = if matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge) { N::Bool } else { n };
                return self.select(V::D(c), V::K(r0), V::K(r1), rn);
            }
        }
        let w = n.width() as u128;
        let x = self.val(a, n);
        let v = match op {
            Op::Add => match b {
                V::K(c) => self.add_k(x, c, n),
                V::D(y) => self.b.iadd(x, y),
            },
            Op::Sub => {
                let y = self.val(b, n);
                self.b.isub(x, y)
            }
            Op::Mul => {
                let y = self.val(b, n);
                self.b.imul(x, y)
            }
            // The host has no 128-bit division: Rust's, through a call.
            Op::Div | Op::Rem if n.width() == 128 => return self.wide_div(op, x, b, n),
            Op::Div | Op::Rem => {
                let y = self.val(b, n);
                match (op, n.signed()) {
                    (Op::Div, false) => self.b.udiv(x, y),
                    (Op::Div, true) => self.b.sdiv(x, y),
                    (_, false) => self.b.urem(x, y),
                    (_, true) => self.b.srem(x, y),
                }
            }
            Op::And => {
                let y = self.val(b, n);
                self.b.band(x, y)
            }
            Op::Or => {
                let y = self.val(b, n);
                self.b.bor(x, y)
            }
            Op::Xor => {
                let y = self.val(b, n);
                self.b.bxor(x, y)
            }
            Op::Shl | Op::Shr => {
                // The amount: as Rust's `as u32`, then past the width 0
                // (or the sign).
                match b {
                    V::K(c) => {
                        if c >= w {
                            if op == Op::Shr && n.signed() {
                                let t = self.b.sshr_imm(x, (w - 1) as i64);
                                return V::D(t);
                            }
                            return V::K(0);
                        }
                        match op {
                            Op::Shl => self.b.ishl_imm(x, c as i64),
                            _ if n.signed() => self.b.sshr_imm(x, c as i64),
                            _ => self.b.ushr_imm(x, c as i64),
                        }
                    }
                    V::D(_) => return V::D(self.shift_dyn(op, x, b, n)),
                }
            }
            Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                let y = self.val(b, n);
                let cc = match (op, n.signed()) {
                    (Op::Eq, _) => IntCC::Equal,
                    (Op::Ne, _) => IntCC::NotEqual,
                    (Op::Lt, false) => IntCC::UnsignedLessThan,
                    (Op::Le, false) => IntCC::UnsignedLessThanOrEqual,
                    (Op::Gt, false) => IntCC::UnsignedGreaterThan,
                    (Op::Ge, false) => IntCC::UnsignedGreaterThanOrEqual,
                    (Op::Lt, true) => IntCC::SignedLessThan,
                    (Op::Le, true) => IntCC::SignedLessThanOrEqual,
                    (Op::Gt, true) => IntCC::SignedGreaterThan,
                    _ => IntCC::SignedGreaterThanOrEqual,
                };
                self.b.icmp(cc, x, y)
            }
        };
        V::D(v)
    }

    /// A 128-bit division or remainder by [`wide_div`], a half a call.
    fn wide_div(&mut self, op: Op, x: Value, b: V, n: N) -> V {
        let y = self.val(b, n);
        let (alo, ahi) = (self.b.ireduce(types::I64, x), {
            let h = self.b.ushr_imm(x, 64);
            self.b.ireduce(types::I64, h)
        });
        let (blo, bhi) = (self.b.ireduce(types::I64, y), {
            let h = self.b.ushr_imm(y, 64);
            self.b.ireduce(types::I64, h)
        });
        let code = (op == Op::Rem) as u128 | ((n.signed() as u128) << 1);
        let args = |hi: bool| -> [(V, N); 5] {
            [(V::K(code | ((hi as u128) << 2)), N::U64), (V::D(alo), N::U64), (V::D(ahi), N::U64), (V::D(blo), N::U64), (V::D(bhi), N::U64)]
        };
        let lo = self.call(wide_div as *const () as usize, &args(false), N::U64, true);
        let hi = self.call(wide_div as *const () as usize, &args(true), N::U64, true);
        let (V::D(lo), V::D(hi)) = (lo, hi) else { return V::K(0) };
        V::D(self.b.iconcat(lo, hi))
    }

    fn add_k(&mut self, x: Value, c: u128, n: N) -> Value {
        if n.width() == 128 {
            let y = self.konst(n, c);
            self.b.iadd(x, y)
        } else {
            self.b.iadd_imm(x, (c & n.mask()) as u64 as i64)
        }
    }

    /// A shift by a computed amount: the amount as a u32 (Rust's `as`),
    /// past the width giving 0 (or the sign, shifting a signed value right).
    fn shift_dyn(&mut self, op: Op, x: Value, b: V, n: N) -> Value {
        let V::D(amt) = b else { unreachable!() };
        let at = self.b.ty(amt);
        // The amount is a u32 of its bits: wider amounts past 2^32 wrap
        // as Rust's `as u32` does.
        let amt32 = if at.bits() > 32 {
            self.b.ireduce(types::I32, amt)
        } else if at.bits() < 32 {
            self.b.uextend(types::I32, amt)
        } else {
            amt
        };
        let w = self.b.iconst(types::I32, n.width() as i64);
        let big = self.b.icmp(IntCC::UnsignedGreaterThanOrEqual, amt32, w);
        let s = match op {
            Op::Shl => self.b.ishl(x, amt32),
            _ if n.signed() => self.b.sshr(x, amt32),
            _ => self.b.ushr(x, amt32),
        };
        let past = if op == Op::Shr && n.signed() {
            self.b.sshr_imm(x, (n.width() - 1) as i64)
        } else {
            self.konst(n, 0)
        };
        self.b.select(big, past, s)
    }

    /// `!a` (bits), or `!a` of a bool.
    fn not_raw(&mut self, a: V, n: N) -> V {
        if !self.live {
            return V::K(0);
        }
        match (a, n) {
            (V::K(x), N::Bool) => V::K((x == 0) as u128),
            (V::K(x), _) => V::K(!x & n.mask()),
            (V::D(x), N::Bool) => {
                let r = self.b.icmp_imm(IntCC::Equal, x, 0);
                if let Some((key, v, k, eq)) = self.facts.get(&x).copied() {
                    self.facts.insert(r, (key, v, k, !eq));
                }
                V::D(r)
            }
            (V::D(x), _) => V::D(self.b.bnot(x)),
        }
    }

    /// `a.wrapping_neg()`.
    pub fn neg(&mut self, a: V, n: N) -> V {
        if !self.live {
            return V::K(0);
        }
        match a {
            V::K(x) => V::K(x.wrapping_neg() & n.mask()),
            V::D(x) => V::D(self.b.ineg(x)),
        }
    }

    /// `a as to` (Rust's `as` between native integers; a bool is 0 or 1).
    fn cast_raw(&mut self, a: V, from: N, to: N) -> V {
        if !self.live {
            return V::K(0);
        }
        if let Some((c, x, y)) = self.sel_of(a) {
            let f = |v: u128| (from.widen(v & from.mask()) as u128) & to.mask();
            return self.select(V::D(c), V::K(f(x)), V::K(f(y)), to);
        }
        match a {
            V::K(x) => V::K((from.widen(x & from.mask()) as u128) & to.mask()),
            V::D(x) => {
                let (fw, tw) = (from.width(), to.width());
                V::D(if fw == tw {
                    x
                } else if fw > tw {
                    self.b.ireduce(to.ir(), x)
                } else if from.signed() {
                    self.b.sextend(to.ir(), x)
                } else {
                    self.b.uextend(to.ir(), x)
                })
            }
        }
    }

    /// `c ? a : b`, all of type `n` (`c` a bool).
    fn select_raw(&mut self, c: V, a: V, b: V, n: N) -> V {
        if !self.live {
            return V::K(0);
        }
        match c {
            V::K(x) => {
                if x != 0 {
                    a
                } else {
                    b
                }
            }
            V::D(cv) => {
                if let (V::K(x), V::K(y)) = (a, b) {
                    let (x, y) = (x & n.mask(), y & n.mask());
                    if x == y {
                        return V::K(x);
                    }
                    let (xv, yv) = (self.konst(n, x), self.konst(n, y));
                    let v = self.b.select(cv, xv, yv);
                    self.sels.insert(v, (cv, x, y));
                    return V::D(v);
                }
                let (x, y) = (self.val(a, n), self.val(b, n));
                V::D(self.b.select(cv, x, y))
            }
        }
    }

    /// `v` as one of two known constants, when it is.
    fn sel_of(&self, v: V) -> Option<(Value, u128, u128)> {
        match v {
            V::D(x) => self.sels.get(&x).copied(),
            V::K(_) => None,
        }
    }

    /// Whether `v` (of type `n`) matches one of `pats`.
    fn test_raw(&mut self, v: V, n: N, pats: &[Pat]) -> V {
        if !self.live {
            return V::K(0);
        }
        let mut acc = V::K(0);
        for p in pats {
            let t = match *p {
                Pat::Any => V::K(1),
                Pat::Is(c) => self.op(Op::Eq, v, V::K(c as u128 & n.mask()), n),
                Pat::Range(lo, hi) => {
                    let a = self.op(Op::Ge, v, V::K(lo as u128 & n.mask()), n);
                    let b = self.op(Op::Le, v, V::K(hi as u128 & n.mask()), n);
                    self.op(Op::And, a, b, N::Bool)
                }
            };
            acc = self.op(Op::Or, acc, t, N::Bool);
            if acc == V::K(1) {
                break;
            }
        }
        acc
    }

    /// Bit counts: `count_ones`, `leading_zeros`, `trailing_zeros` of `a`
    /// (of type `n`), as a u32.
    pub fn count(&mut self, which: Count, a: V, n: N) -> V {
        if !self.live {
            return V::K(0);
        }
        match a {
            V::K(x) => {
                let x = x & n.mask();
                V::K(match which {
                    Count::Ones => x.count_ones(),
                    Count::Leading => x.leading_zeros() - (128 - n.width()),
                    Count::Trailing => x.trailing_zeros().min(n.width()),
                } as u128)
            }
            V::D(x) => {
                let r = match which {
                    Count::Ones => self.b.popcnt(x),
                    Count::Leading => self.b.clz(x),
                    Count::Trailing => self.b.ctz(x),
                };
                let to = N::U32;
                V::D(match n.width() {
                    32 => r,
                    w if w > 32 => self.b.ireduce(to.ir(), r),
                    _ => self.b.uextend(to.ir(), r),
                })
            }
        }
    }
}

/// Which bits a count counts.
#[derive(Clone, Copy, Debug)]
pub enum Count {
    Ones,
    Leading,
    Trailing,
}

/// `x op y` on known values of type `n`.
fn fold(op: Op, x: u128, y: u128, n: N) -> u128 {
    let m = n.mask();
    let (x, y) = (x & m, y);
    let w = n.width() as u128;
    let sx = n.widen(x);
    let r = match op {
        Op::Add => x.wrapping_add(y),
        Op::Sub => x.wrapping_sub(y),
        Op::Mul => x.wrapping_mul(y),
        Op::Div | Op::Rem => {
            let y = y & m;
            if y == 0 {
                return 0;
            }
            if n.signed() {
                let (a, b) = (sx, n.widen(y));
                (if op == Op::Div { a.wrapping_div(b) } else { a.wrapping_rem(b) }) as u128
            } else if op == Op::Div {
                x / y
            } else {
                x % y
            }
        }
        Op::And => x & y,
        Op::Or => x | y,
        Op::Xor => x ^ y,
        Op::Shl => {
            if y >= w {
                0
            } else {
                x << y
            }
        }
        Op::Shr => {
            if n.signed() {
                if y >= w {
                    if sx < 0 {
                        u128::MAX
                    } else {
                        0
                    }
                } else {
                    (sx >> y) as u128
                }
            } else if y >= w {
                0
            } else {
                x >> y
            }
        }
        Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let y = y & m;
            let c = if n.signed() {
                let sy = n.widen(y);
                match op {
                    Op::Eq => sx == sy,
                    Op::Ne => sx != sy,
                    Op::Lt => sx < sy,
                    Op::Le => sx <= sy,
                    Op::Gt => sx > sy,
                    _ => sx >= sy,
                }
            } else {
                match op {
                    Op::Eq => x == y,
                    Op::Ne => x != y,
                    Op::Lt => x < y,
                    Op::Le => x <= y,
                    Op::Gt => x > y,
                    _ => x >= y,
                }
            };
            return c as u128;
        }
    };
    r & m
}

/// 128-bit division for hosts without it: `op` bit 0 the remainder, bit 1
/// signed, bit 2 the result's high half. A zero divisor (or the signed
/// quotient that overflows) panics, as the interpreter's does.
extern "C" fn wide_div(_machine: usize, op: u64, alo: u64, ahi: u64, blo: u64, bhi: u64) -> u64 {
    let a = ((ahi as u128) << 64) | alo as u128;
    let b = ((bhi as u128) << 64) | blo as u128;
    let r = match op & 3 {
        0 => a / b,
        1 => a % b,
        2 => ((a as i128) / (b as i128)) as u128,
        _ => ((a as i128) % (b as i128)) as u128,
    };
    if op & 4 != 0 {
        (r >> 64) as u64
    } else {
        r as u64
    }
}

thread_local! {
    /// (`MACHINE_JIT_SCOPES`) The step and part being emitted, and the
    /// scopes open within it.
    static TAG: std::cell::RefCell<(u32, Vec<u32>)> = const { std::cell::RefCell::new((0, Vec::new())) };
}
static SCOPE_NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

/// `MACHINE_JIT_SCOPES`: compiled code is tagged with the scope it was
/// emitted in (a lowered fn or unit) as well as its step and part, for a
/// profile's samples by scope (`MACHINE_JIT_BIN` writes the names).
pub fn scopes_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("MACHINE_JIT_SCOPES").is_some())
}

fn scope_id(name: &'static str) -> u32 {
    let mut names = SCOPE_NAMES.lock().unwrap();
    match names.iter().position(|n| *n == name) {
        Some(i) => i as u32,
        None => {
            names.push(name);
            names.len() as u32 - 1
        }
    }
}

/// The scopes' names, by number.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn scope_names() -> Vec<&'static str> {
    SCOPE_NAMES.lock().unwrap().clone()
}

// -- waits ------------------------------------------------------------------------
//
// A run that goes round on one bus read and nothing else only waits: what
// its rounds do depends on the value read, and (shown here as the round
// is emitted) on some of its bits alone (`research/wait-loops`).

/// Which bits of the value read can change a value: `bits` of them, each
/// its own bit of the value where `bitwise` (bit i by bit i alone), and of
/// those only the ones a host value `dynm` has set, when there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Dep {
    bits: u64,
    bitwise: bool,
    dynm: Option<Value>,
}

impl Dep {
    /// By either.
    fn either(a: Option<Dep>, b: Option<Dep>) -> Option<Dep> {
        match (a, b) {
            (None, None) => None,
            (Some(x), None) | (None, Some(x)) => Some(Dep { bitwise: false, ..x }),
            (Some(x), Some(y)) => Some(Dep { bits: x.bits | y.bits, bitwise: false, dynm: if x.dynm == y.dynm { x.dynm } else { None } }),
        }
    }
}

#[derive(Default)]
struct Waits {
    /// Followed at all: a run short enough to be a wait (`Em::wait_on`).
    on: bool,
    /// The value read, and the calls and reads made where the code is not
    /// rare; what rules the run out.
    read: Option<Value>,
    reads: u32,
    calls: u32,
    called: Vec<usize>,
    bad: Option<&'static str>,
    /// Emitting rare code; within a place's own reads; under a branch.
    cold: u32,
    inner: u32,
    ctl: u32,
    /// What each value, local and range of the machine's bits depends on.
    vals: HashMap<Value, Dep>,
    slots: HashMap<usize, Dep>,
    fields: Vec<(u64, u64, Dep)>,
    /// The conditions the code is under that depend on the value read.
    under: Vec<Dep>,
    /// The machine's bits read before they were written, and written
    /// (not under a branch).
    live_in: Vec<(u64, u64)>,
    written: Vec<(u64, u64)>,
    /// Fields whose coming round the same is not this analysis' to show
    /// (the time, the counts: the caller's).
    exempt: Vec<(usize, usize)>,
    /// Reads of memory where the code is not rare (direct memory: what
    /// they read stands while nothing writes it).
    mem_reads: u32,
    /// Which of the `live_in` ranges (by number, bit 63: one past the
    /// 63rd) each value, local and written range of the machine's bits
    /// was made from; those the conditions the code is under were made
    /// from; and every range written, under a branch or not.
    srcs: HashMap<Value, u64>,
    slot_srcs: HashMap<usize, u64>,
    field_srcs: Vec<(u64, u64, u64)>,
    under_srcs: Vec<u64>,
    wrote: Vec<(u64, u64)>,
}

impl Waits {
    fn of(&self, v: V) -> Option<Dep> {
        match v {
            V::D(x) => self.vals.get(&x).copied(),
            V::K(_) => None,
        }
    }

    /// `v` depends as `d` too.
    fn add(&mut self, v: V, d: Option<Dep>) {
        if let (V::D(x), Some(d)) = (v, d) {
            let now = match self.vals.get(&x) {
                Some(o) if *o != d => Dep::either(Some(*o), Some(d)).unwrap(),
                _ => d,
            };
            self.vals.insert(x, now);
        }
    }

    /// What a value written here depends on: itself, and the conditions
    /// (which a host value written under them carries from here on: it is
    /// read back as itself).
    fn written_as(&mut self, v: V) -> Option<Dep> {
        let d = self.under.iter().fold(self.of(v), |a, u| Dep::either(a, Some(*u)));
        if !self.under.is_empty() {
            self.add(v, d);
        }
        d
    }

    fn range_dep(&self, lo: u64, hi: u64) -> Option<Dep> {
        let mut d = None;
        for (a, b, x) in &self.fields {
            if *a < hi && lo < *b {
                d = if d.is_none() && *a == lo && *b == hi { Some(*x) } else { Dep::either(d, Some(*x)) };
            }
        }
        d
    }

    /// The machine's bits `lo..hi` are read: what of them was not written
    /// first is the round's to find as the last round left it. Which of
    /// `live_in` that is (`srcs`).
    fn reads_range(&mut self, lo: u64, hi: u64) -> u64 {
        let mut left = vec![(lo, hi)];
        for (a, b) in &self.written {
            left = left.into_iter().flat_map(|(l, h)| if *a >= h || *b <= l { vec![(l, h)] } else { [(l, (*a).max(l)), ((*b).min(h), h)].into_iter().filter(|(x, y)| x < y).collect() }).collect();
        }
        let mut bits = 0;
        for r in left {
            let i = match self.live_in.iter().position(|x| *x == r) {
                Some(i) => i,
                None => {
                    self.live_in.push(r);
                    self.live_in.len() - 1
                }
            };
            bits |= 1u64 << i.min(63);
        }
        bits
    }

    fn src(&self, v: V) -> u64 {
        match v {
            V::D(x) => self.srcs.get(&x).copied().unwrap_or(0),
            V::K(_) => 0,
        }
    }

    fn add_src(&mut self, v: V, s: u64) {
        if let (V::D(x), true) = (v, s != 0) {
            *self.srcs.entry(x).or_insert(0) |= s;
        }
    }

    /// What a value written here was made from: itself, and the
    /// conditions.
    fn written_src(&self, v: V) -> u64 {
        self.under_srcs.iter().fold(self.src(v), |a, u| a | u)
    }

    fn range_src(&self, lo: u64, hi: u64) -> u64 {
        self.field_srcs.iter().filter(|(a, b, _)| *a < hi && lo < *b).fold(0, |x, (_, _, s)| x | s)
    }

    fn live(&self, lo: u64, hi: u64) -> bool {
        self.live_in.iter().any(|(a, b)| *a < hi && lo < *b)
    }
}

/// The machine's bits a place is (for a place chosen as the code runs,
/// all it may be), and whether it is surely those.
fn place_bits(p: &Place, out: &mut Vec<(u64, u64)>) -> bool {
    match p {
        Place::Mem { off, n, .. } => {
            out.push((*off as u64 * 8, *off as u64 * 8 + n.width() as u64));
            true
        }
        Place::Bits { off, shift, width, .. } => {
            out.push((*off as u64 * 8 + *shift as u64, *off as u64 * 8 + (*shift + *width) as u64));
            true
        }
        Place::Local(_) => true,
        Place::Elem { base, stride, count, off, index, n, .. } => match index {
            V::K(k) if (*k as usize) < *count => {
                let o = (base + (*k as usize) * stride + off) as u64 * 8;
                out.push((o, o + n.width() as u64));
                true
            }
            _ => {
                out.push((*base as u64 * 8, (*base + stride * count) as u64 * 8));
                false
            }
        },
        Place::Switch { arms, .. } => {
            for (_, p) in arms {
                place_bits(p, out);
            }
            arms.len() == 1
        }
    }
}

/// A wait, as found: the bits of the value read that matter (`bits`, of
/// them those `dynm` has set).
#[derive(Clone, Copy, Debug)]
pub struct Wait {
    pub bits: u64,
    pub dynm: Option<V>,
}

impl<'a> Em<'a> {
    pub fn op(&mut self, op: Op, a: V, b: V, n: N) -> V {
        let r = self.op_raw(op, a, b, n);
        if !self.w.on {
            return r;
        }
        let from = self.w.src(a) | self.w.src(b);
        self.w.add_src(r, from);
        let (da, db) = (self.w.of(a), self.w.of(b));
        if r != a && r != b && (da.is_some() || db.is_some()) {
            let d = match (op, da, db, a, b) {
                // Bit by bit: a mask keeps some, a host value's mask some
                // of them as the code runs.
                (Op::And, Some(x), None, _, V::K(k)) | (Op::And, None, Some(x), V::K(k), _) if x.bitwise => Some(Dep { bits: x.bits & k as u64, ..x }),
                (Op::And, Some(x), None, _, V::D(y)) | (Op::And, None, Some(x), V::D(y), _) if x.bitwise => Some(Dep { dynm: x.dynm.or(Some(y)), ..x }),
                (Op::Or | Op::Xor, Some(x), None, _, _) | (Op::Or | Op::Xor, None, Some(x), _, _) if x.bitwise => Some(x),
                _ => Dep::either(da, db),
            };
            self.w.add(r, d);
        }
        r
    }

    pub fn not(&mut self, a: V, n: N) -> V {
        let r = self.not_raw(a, n);
        if self.w.on {
            let from = self.w.src(a);
            self.w.add_src(r, from);
        }
        if self.w.on && r != a {
            let d = self.w.of(a).map(|x| Dep { bitwise: x.bitwise && n != N::Bool, ..x });
            self.w.add(r, d);
        }
        r
    }

    pub fn cast(&mut self, a: V, from: N, to: N) -> V {
        let r = self.cast_raw(a, from, to);
        if self.w.on {
            let of = self.w.src(a);
            self.w.add_src(r, of);
        }
        if self.w.on && r != a {
            let d = self.w.of(a).map(|x| if x.bitwise && !from.signed() && to != N::Bool { Dep { bits: x.bits & to.mask() as u64, ..x } } else { Dep { bitwise: false, ..x } });
            self.w.add(r, d);
        }
        r
    }

    pub fn select(&mut self, c: V, a: V, b: V, n: N) -> V {
        let r = self.select_raw(c, a, b, n);
        if self.w.on {
            let d = Dep::either(Dep::either(self.w.of(c), self.w.of(a)), self.w.of(b));
            self.w.add(r, d);
            let from = self.w.src(c) | self.w.src(a) | self.w.src(b);
            self.w.add_src(r, from);
        }
        r
    }

    pub fn test(&mut self, v: V, n: N, pats: &[Pat]) -> V {
        let r = self.test_raw(v, n, pats);
        if self.w.on {
            let d = Dep::either(self.w.of(v), None);
            self.w.add(r, d);
            let from = self.w.src(v);
            self.w.add_src(r, from);
        }
        r
    }

    pub fn get(&mut self, s: Slot) -> V {
        let r = self.get_raw(s);
        // (The local's note, whatever value the backend hands back for it:
        // the same value as was set, by one backend, a new one by another.)
        if self.w.on {
            if let (V::D(x), Some(d)) = (r, self.w.slots.get(&s.0).copied()) {
                self.w.vals.insert(x, d);
            }
            let from = self.w.slot_srcs.get(&s.0).copied().unwrap_or(0);
            self.w.add_src(r, from);
        }
        r
    }

    pub fn set(&mut self, s: Slot, v: V) {
        // (A local's dependence only grows: a branch may not have set it.)
        if !self.w.on {
            return self.set_raw(s, v);
        }
        // (Set where nothing branches, the local's note is the value's;
        // under a branch it only grows: the other way may not have set it.)
        let from = self.w.written_src(v);
        if self.w.ctl == 0 {
            self.w.slot_srcs.insert(s.0, from);
        } else {
            *self.w.slot_srcs.entry(s.0).or_insert(0) |= from;
        }
        let d = self.w.written_as(v);
        if self.w.ctl == 0 {
            match d {
                Some(d) => {
                    self.w.slots.insert(s.0, d);
                }
                None => {
                    self.w.slots.remove(&s.0);
                }
            }
        } else if let Some(d) = d {
            let now = match self.w.slots.get(&s.0).copied() {
                Some(o) if o != d => Dep::either(Some(o), Some(d)).unwrap(),
                _ => d,
            };
            self.w.slots.insert(s.0, now);
        }
        self.set_raw(s, v)
    }

    pub fn read(&mut self, p: &Place) -> V {
        if !self.w.on {
            return self.read_raw(p);
        }
        let mut bits = Vec::new();
        place_bits(p, &mut bits);
        let mut from = 0;
        if self.w.inner == 0 && self.live {
            for (lo, hi) in &bits {
                from |= self.w.reads_range(*lo, *hi);
            }
        }
        self.w.inner += 1;
        let r = self.read_raw(p);
        self.w.inner -= 1;
        for (lo, hi) in &bits {
            from |= self.w.range_src(*lo, *hi);
        }
        self.w.add_src(r, from);
        if self.w.of(r).is_none() {
            for (lo, hi) in &bits {
                let d = self.w.range_dep(*lo, *hi);
                self.w.add(r, d);
            }
        }
        r
    }

    pub fn load(&mut self, off: usize, n: N) -> V {
        if !self.w.on {
            return self.load_raw(off, n);
        }
        let (lo, hi) = (off as u64 * 8, off as u64 * 8 + n.width() as u64);
        let mut from = self.w.range_src(lo, hi);
        if self.w.inner == 0 && self.live {
            from |= self.w.reads_range(lo, hi);
        }
        let r = self.load_raw(off, n);
        self.w.add_src(r, from);
        if self.w.of(r).is_none() {
            let d = self.w.range_dep(lo, hi);
            self.w.add(r, d);
        }
        r
    }

    /// The machine's bits `lo..hi` are written `v` (surely, when `sure`).
    fn w_wrote(&mut self, lo: u64, hi: u64, v: V, sure: bool) {
        if !self.w.on {
            return;
        }
        if let Some(d) = self.w.written_as(v) {
            self.w.fields.push((lo, hi, d));
        }
        let from = self.w.written_src(v);
        self.w.field_srcs.push((lo, hi, from));
        self.w.wrote.push((lo, hi));
        if sure && self.w.ctl == 0 && self.live {
            self.w.written.push((lo, hi));
        }
    }

    pub fn write(&mut self, p: &Place, v: V) {
        // (A whole field goes by `store`, a local by `set`, a choice of
        // places by this again: the bits of a field, and an element
        // chosen as the code runs, here.)
        if !self.w.on {
            return self.write_raw(p, v);
        }
        match p {
            Place::Bits { .. } | Place::Elem { index: V::D(_), .. } => {
                let mut bits = Vec::new();
                let sure = place_bits(p, &mut bits);
                self.w.inner += 1;
                self.write_raw(p, v);
                self.w.inner -= 1;
                for (lo, hi) in bits {
                    self.w_wrote(lo, hi, v, sure);
                }
            }
            Place::Switch { .. } => {
                // (Which arm is not known here: under a branch.)
                self.w.ctl += 1;
                self.write_raw(p, v);
                self.w.ctl -= 1;
            }
            _ => self.write_raw(p, v),
        }
    }

    pub fn store(&mut self, off: usize, n: N, v: V) {
        self.store_raw(off, n, v);
        // (Within a place's own write the bits written are the place's.)
        if self.w.inner == 0 {
            self.w_wrote(off as u64 * 8, off as u64 * 8 + n.width() as u64, v, true);
        }
    }

    pub fn if_(&mut self, c: V, t: impl FnOnce(&mut Self), f: impl FnOnce(&mut Self)) {
        if !self.w.on {
            return self.if_raw(c, t, f);
        }
        let d = match c {
            V::D(_) => self.w.of(c),
            V::K(_) => None,
        };
        let branch = matches!(c, V::D(_));
        if let Some(d) = d {
            self.w.under.push(d);
        }
        if branch {
            let from = self.w.src(c);
            self.w.under_srcs.push(from);
        }
        self.w.ctl += branch as u32;
        self.if_raw(c, t, f);
        self.w.ctl -= branch as u32;
        if branch {
            self.w.under_srcs.pop();
        }
        if d.is_some() {
            self.w.under.pop();
        }
    }

    pub fn cold(&mut self, c: V, f: impl FnOnce(&mut Self)) {
        self.w.cold += 1;
        self.cold_raw(c, f);
        self.w.cold -= 1;
    }

    /// What `f` emits is the step's keeping (its fetch's time): no doing
    /// of a round's, for a wait.
    pub fn wait_aside(&mut self, f: impl FnOnce(&mut Self)) {
        self.w.cold += 1;
        f(self);
        self.w.cold -= 1;
    }

    /// The value a bus read's shim answered (the generator says so after
    /// the call): what a wait waits on.
    pub fn note_bus_read(&mut self, v: V, n: N) {
        if !self.w.on || self.w.cold != 0 {
            return;
        }
        self.w.reads += 1;
        if let V::D(x) = v {
            self.w.read = Some(x);
            let bits = if n.width() >= 64 { u64::MAX } else { (1u64 << n.width()) - 1 };
            self.w.vals.insert(x, Dep { bits, bitwise: true, dynm: None });
        }
    }

    /// The run is short enough to be a wait: what it does is followed.
    pub(crate) fn wait_on(&mut self, on: bool) {
        self.w.on = on;
    }

    /// Fields that move every round by design (the time, the counts):
    /// not asked to come round the same.
    pub fn wait_exempt(&mut self, ranges: &[(usize, usize)]) {
        self.w.exempt.extend_from_slice(ranges);
    }

    /// Whether the run, going round while `c` holds, only waits: the bits
    /// of the value it read that matter, or why it does not.
    pub fn wait_found(&mut self, c: V) -> Result<Wait, String> {
        if let Some(why) = self.w.bad {
            return Err(why.to_string());
        }
        // On a device (one read of a bus, by its shim), or on nothing but
        // memory and the registers (what an interrupt's handler will
        // change: no bus is reached where the code is not rare).
        let device = self.w.reads == 1 && self.w.read.is_some() && self.w.calls == 1;
        let quiet = self.w.reads == 0 && self.w.calls == 0;
        if !device && !quiet {
            return Err(format!("{} bus reads, {} calls where the code is not rare (at {:x?})", self.w.reads, self.w.calls, self.w.called));
        }
        // The condition, and what it is under; and what the round writes
        // from the value read and reads before it writes.
        let mut d = if device { self.w.written_as(c) } else { None };
        if device {
            for (lo, hi, x) in self.w.fields.clone() {
                if self.w.live(lo, hi) {
                    d = Dep::either(d, Some(x)).map(|y| if d.is_none() { x } else { y });
                }
            }
        }
        // What the round writes and reads first comes round the same: it
        // is made of nothing the round itself writes (a count that goes
        // down is; a register loaded from memory is not).
        for (lo, hi, from) in self.w.field_srcs.clone() {
            if !self.w.live(lo, hi) {
                continue;
            }
            if self.w.exempt.iter().any(|(o, l)| lo / 8 >= *o as u64 && hi.div_ceil(8) <= (*o + *l) as u64) {
                continue;
            }
            if from >> 63 != 0 {
                return Err(format!("the field at {} is read and written, from too much to follow", lo / 8));
            }
            for i in (0..63).filter(|i| from >> i & 1 != 0) {
                let (a, b) = self.w.live_in[i];
                if self.w.wrote.iter().any(|(x, y)| *x < b && a < *y) {
                    return Err(format!("the field at {} is read, then written from what the round writes (the field at {})", lo / 8, a / 8));
                }
            }
        }
        match (device, d) {
            (true, Some(d)) => Ok(Wait { bits: d.bits, dynm: d.dynm.map(V::D) }),
            (true, None) => Err("going round does not depend on the value read".to_string()),
            (false, _) => Ok(Wait { bits: 0, dynm: None }),
        }
    }

    pub fn loop_back(&mut self, c: V, then: impl FnOnce(&mut Self)) {
        self.loop_back_raw(c, then)
    }

    /// `wait_found`, where the run is one, and said under
    /// `MACHINE_JIT_STATS` either way.
    pub fn wait_at(&mut self, c: V) -> Option<Wait> {
        if !self.live || !self.w.on {
            return None;
        }
        let w = self.wait_found(c);
        if std::env::var_os("MACHINE_JIT_STATS").is_some() {
            match &w {
                Ok(_) if self.w.reads == 0 => eprintln!("machine-jit: a wait on memory ({} steps, {} reads of it)", self.steps, self.w.mem_reads),
                Ok(w) => eprintln!("machine-jit: a wait: the bits {:#x} of the value read{}", w.bits, if w.dynm.is_some() { " (of them those a register has set)" } else { "" }),
                Err(why) => eprintln!("machine-jit: not a wait ({} steps, {} reads, {} calls): {why}", self.steps, self.w.reads, self.w.calls),
            }
        }
        w.ok()
    }

    /// A wait's bits as a value of 64 bits.
    pub fn wait_mask(&mut self, w: &Wait) -> V {
        match w.dynm {
            None => V::K(w.bits as u128),
            Some(V::K(k)) => V::K(w.bits as u128 & k),
            Some(V::D(y)) => {
                let y = if self.b.ty(y).bits() < 64 { self.b.uextend(types::I64, y) } else { y };
                let k = self.konst(N::U64, w.bits as u128);
                V::D(self.b.band(y, k))
            }
        }
    }
}
