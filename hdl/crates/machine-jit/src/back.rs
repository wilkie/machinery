//! What the emitter (`Em`) emits to: a function being built, as values,
//! blocks with parameters, variables and the few instructions the
//! emitter uses. `Em` and `build` name nothing of Cranelift's; `Cl` is
//! Cranelift's function builder behind the trait, and another backend (a
//! WebAssembly writer, a one-pass host emitter) is another
//! implementation.
//!
//! The handles (`Val`, `Blk`, `Var`, `Sig`) are numbers a backend gives
//! out and takes back; they mean nothing between backends.

#[cfg(not(target_arch = "wasm32"))]
pub use cl::Cl;

/// A value of the function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Val(pub u32);
/// A block of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Blk(pub u32);
/// A variable (a value that differs by the path taken; the backend makes
/// the joins).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Var(pub u32);
/// A signature of a function called by address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sig(pub u32);

/// An integer type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum T {
    I8,
    I16,
    I32,
    I64,
    I128,
}

impl T {
    pub fn bits(self) -> u32 {
        match self {
            T::I8 => 8,
            T::I16 => 16,
            T::I32 => 32,
            T::I64 => 64,
            T::I128 => 128,
        }
    }
}

/// The types by the names the emitter has always used.
pub mod types {
    use super::T;
    pub const I8: T = T::I8;
    pub const I16: T = T::I16;
    pub const I32: T = T::I32;
    pub const I64: T = T::I64;
    pub const I128: T = T::I128;
}

/// A comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cc {
    Equal,
    NotEqual,
    UnsignedLessThan,
    UnsignedLessThanOrEqual,
    UnsignedGreaterThan,
    UnsignedGreaterThanOrEqual,
    SignedLessThan,
    SignedLessThanOrEqual,
    SignedGreaterThan,
    SignedGreaterThanOrEqual,
}

/// The function being built. Instructions go at the end of the current
/// block; a block is sealed once all that jump to it are emitted.
pub trait Back {
    /// The type of an address of the host.
    fn ptr(&self) -> T;

    // -- values ---------------------------------------------------------
    fn iconst(&mut self, t: T, c: i64) -> Val;
    fn iadd(&mut self, a: Val, b: Val) -> Val;
    fn isub(&mut self, a: Val, b: Val) -> Val;
    fn imul(&mut self, a: Val, b: Val) -> Val;
    fn udiv(&mut self, a: Val, b: Val) -> Val;
    fn urem(&mut self, a: Val, b: Val) -> Val;
    fn sdiv(&mut self, a: Val, b: Val) -> Val;
    fn srem(&mut self, a: Val, b: Val) -> Val;
    fn band(&mut self, a: Val, b: Val) -> Val;
    fn bor(&mut self, a: Val, b: Val) -> Val;
    fn bxor(&mut self, a: Val, b: Val) -> Val;
    fn ishl(&mut self, a: Val, b: Val) -> Val;
    fn ushr(&mut self, a: Val, b: Val) -> Val;
    fn sshr(&mut self, a: Val, b: Val) -> Val;
    fn iadd_imm(&mut self, a: Val, c: i64) -> Val;
    fn imul_imm(&mut self, a: Val, c: i64) -> Val;
    fn ishl_imm(&mut self, a: Val, c: i64) -> Val;
    fn ushr_imm(&mut self, a: Val, c: i64) -> Val;
    fn sshr_imm(&mut self, a: Val, c: i64) -> Val;
    fn ineg(&mut self, a: Val) -> Val;
    fn bnot(&mut self, a: Val) -> Val;
    fn clz(&mut self, a: Val) -> Val;
    fn ctz(&mut self, a: Val) -> Val;
    fn popcnt(&mut self, a: Val) -> Val;
    /// 1 or 0, an `I8`.
    fn icmp(&mut self, cc: Cc, a: Val, b: Val) -> Val;
    fn icmp_imm(&mut self, cc: Cc, a: Val, c: i64) -> Val;
    fn select(&mut self, c: Val, a: Val, b: Val) -> Val;
    fn uextend(&mut self, t: T, a: Val) -> Val;
    fn sextend(&mut self, t: T, a: Val) -> Val;
    fn ireduce(&mut self, t: T, a: Val) -> Val;
    /// An `I128` of two `I64`s.
    fn iconcat(&mut self, lo: Val, hi: Val) -> Val;
    /// A value's type.
    fn ty(&self, v: Val) -> T;
    /// `v`, a constant made by `iconst`, is `c` after all (a trial's
    /// branch decided once the trial is over).
    fn reconst(&mut self, v: Val, t: T, c: i64);

    // -- memory, calls, traps -------------------------------------------
    /// The `t` at `base + off` (the host's memory, an access that cannot
    /// fault).
    fn load(&mut self, t: T, base: Val, off: i32) -> Val;
    fn store(&mut self, v: Val, base: Val, off: i32);
    /// The signature of a function of the host's convention.
    fn sig(&mut self, params: &[T], ret: T) -> Sig;
    fn call_indirect(&mut self, sig: Sig, f: Val, args: &[Val]) -> Val;
    /// The function stops here (a user trap `code`); the block is ended.
    fn trap(&mut self, code: u8);

    // -- control ---------------------------------------------------------
    fn create_block(&mut self) -> Blk;
    fn append_block_param(&mut self, b: Blk, t: T) -> Val;
    fn switch_to_block(&mut self, b: Blk);
    fn seal_block(&mut self, b: Blk);
    fn current_block(&self) -> Option<Blk>;
    /// `b` seldom runs (laid out apart, where the backend lays code out).
    fn set_cold_block(&mut self, b: Blk);
    fn is_cold(&self, b: Blk) -> bool;
    fn jump(&mut self, b: Blk, args: &[Val]);
    fn brif(&mut self, c: Val, t: Blk, targs: &[Val], f: Blk, fargs: &[Val]);
    /// To the block `v` (an `I32`) names, else `default`.
    fn switch(&mut self, v: Val, arms: &[(u128, Blk)], default: Blk);
    /// The function returns `v` (an `I32`).
    fn ret(&mut self, v: Val);

    // -- variables -------------------------------------------------------
    fn declare_var(&mut self, t: T) -> Var;
    fn def_var(&mut self, v: Var, x: Val);
    fn use_var(&mut self, v: Var) -> Val;

    // -- what the emitter asks of its own output ---------------------------
    /// What is emitted from here carries `loc` (a step and its part, for
    /// profiles).
    fn set_srcloc(&mut self, loc: u32);
    /// Instructions and blocks made so far.
    fn num_insts(&self) -> usize;
    fn num_blocks(&self) -> usize;
    /// Whether nothing on any way to here (the end of `cur`) from a point
    /// (in block `from`, when `insts` instructions and `blocks` blocks
    /// had been made) stored to memory or called out; false when a way
    /// here does not pass that point.
    fn clean_since(&self, cur: Blk, from: Blk, insts: usize, blocks: usize) -> bool;
}

#[cfg(not(target_arch = "wasm32"))]
mod cl {
use super::{Back, Blk, Cc, Sig, Val, Var, T};
use cranelift_codegen::ir::condcodes::IntCC as ClCc;
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, MemFlags, Signature};
use cranelift_codegen::isa::CallConv;
use cranelift_frontend::{FunctionBuilder, Switch, Variable};

/// Cranelift's function builder as a backend.
pub struct Cl<'f> {
    pub b: FunctionBuilder<'f>,
    ptr: ir::Type,
    cc: CallConv,
}

fn ty(t: T) -> ir::Type {
    match t {
        T::I8 => ir::types::I8,
        T::I16 => ir::types::I16,
        T::I32 => ir::types::I32,
        T::I64 => ir::types::I64,
        T::I128 => ir::types::I128,
    }
}

fn t_of(t: ir::Type) -> T {
    match t.bits() {
        8 => T::I8,
        16 => T::I16,
        32 => T::I32,
        64 => T::I64,
        _ => T::I128,
    }
}

fn cc(c: Cc) -> ClCc {
    match c {
        Cc::Equal => ClCc::Equal,
        Cc::NotEqual => ClCc::NotEqual,
        Cc::UnsignedLessThan => ClCc::UnsignedLessThan,
        Cc::UnsignedLessThanOrEqual => ClCc::UnsignedLessThanOrEqual,
        Cc::UnsignedGreaterThan => ClCc::UnsignedGreaterThan,
        Cc::UnsignedGreaterThanOrEqual => ClCc::UnsignedGreaterThanOrEqual,
        Cc::SignedLessThan => ClCc::SignedLessThan,
        Cc::SignedLessThanOrEqual => ClCc::SignedLessThanOrEqual,
        Cc::SignedGreaterThan => ClCc::SignedGreaterThan,
        Cc::SignedGreaterThanOrEqual => ClCc::SignedGreaterThanOrEqual,
    }
}

#[inline]
fn v(x: Val) -> ir::Value {
    ir::Value::from_u32(x.0)
}
#[inline]
fn val(x: ir::Value) -> Val {
    Val(x.as_u32())
}
#[inline]
fn blk(x: Blk) -> ir::Block {
    ir::Block::from_u32(x.0)
}
#[inline]
fn args(xs: &[Val]) -> Vec<ir::BlockArg> {
    xs.iter().map(|x| v(*x).into()).collect()
}

impl<'f> Cl<'f> {
    /// The builder, its entry block made and current: the function's two
    /// parameters (the machine's address, the step to enter at).
    pub fn new(mut b: FunctionBuilder<'f>, ptr: ir::Type, cc: CallConv) -> (Self, Val, Val) {
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        b.seal_block(entry);
        let machine = b.block_params(entry)[0];
        let from = b.block_params(entry)[1];
        (Cl { b, ptr, cc }, val(machine), val(from))
    }

    pub fn finish(self) {
        self.b.finalize();
    }
}

macro_rules! bin {
    ($($name:ident),*) => { $(fn $name(&mut self, a: Val, b: Val) -> Val { val(self.b.ins().$name(v(a), v(b))) })* };
}
macro_rules! bin_imm {
    ($($name:ident),*) => { $(fn $name(&mut self, a: Val, c: i64) -> Val { val(self.b.ins().$name(v(a), c)) })* };
}
macro_rules! un {
    ($($name:ident),*) => { $(fn $name(&mut self, a: Val) -> Val { val(self.b.ins().$name(v(a))) })* };
}

impl Back for Cl<'_> {
    fn ptr(&self) -> T {
        t_of(self.ptr)
    }

    fn iconst(&mut self, t: T, c: i64) -> Val {
        val(self.b.ins().iconst(ty(t), c))
    }
    bin!(iadd, isub, imul, udiv, urem, sdiv, srem, band, bor, bxor, ishl, ushr, sshr);
    bin_imm!(iadd_imm, imul_imm, ishl_imm, ushr_imm, sshr_imm);
    un!(ineg, bnot, clz, ctz, popcnt);
    fn icmp(&mut self, c: Cc, a: Val, b: Val) -> Val {
        val(self.b.ins().icmp(cc(c), v(a), v(b)))
    }
    fn icmp_imm(&mut self, c: Cc, a: Val, k: i64) -> Val {
        val(self.b.ins().icmp_imm(cc(c), v(a), k))
    }
    fn select(&mut self, c: Val, a: Val, b: Val) -> Val {
        val(self.b.ins().select(v(c), v(a), v(b)))
    }
    fn uextend(&mut self, t: T, a: Val) -> Val {
        val(self.b.ins().uextend(ty(t), v(a)))
    }
    fn sextend(&mut self, t: T, a: Val) -> Val {
        val(self.b.ins().sextend(ty(t), v(a)))
    }
    fn ireduce(&mut self, t: T, a: Val) -> Val {
        val(self.b.ins().ireduce(ty(t), v(a)))
    }
    fn iconcat(&mut self, lo: Val, hi: Val) -> Val {
        val(self.b.ins().iconcat(v(lo), v(hi)))
    }
    fn ty(&self, x: Val) -> T {
        t_of(self.b.func.dfg.value_type(v(x)))
    }
    fn reconst(&mut self, x: Val, t: T, c: i64) {
        let inst = self.b.func.dfg.value_def(v(x)).unwrap_inst();
        self.b.func.dfg.replace(inst).iconst(ty(t), c);
    }

    fn load(&mut self, t: T, base: Val, off: i32) -> Val {
        val(self.b.ins().load(ty(t), MemFlags::trusted(), v(base), off))
    }
    fn store(&mut self, x: Val, base: Val, off: i32) {
        self.b.ins().store(MemFlags::trusted(), v(x), v(base), off);
    }
    fn sig(&mut self, params: &[T], ret: T) -> Sig {
        let mut s = Signature::new(self.cc);
        for p in params {
            s.params.push(AbiParam::new(ty(*p)));
        }
        s.returns.push(AbiParam::new(ty(ret)));
        Sig(self.b.import_signature(s).as_u32())
    }
    fn call_indirect(&mut self, sig: Sig, f: Val, xs: &[Val]) -> Val {
        let a: Vec<ir::Value> = xs.iter().map(|x| v(*x)).collect();
        let call = self.b.ins().call_indirect(ir::SigRef::from_u32(sig.0), v(f), &a);
        val(self.b.inst_results(call)[0])
    }
    fn trap(&mut self, code: u8) {
        self.b.ins().trap(ir::TrapCode::user(code).unwrap());
    }

    fn create_block(&mut self) -> Blk {
        Blk(self.b.create_block().as_u32())
    }
    fn append_block_param(&mut self, b: Blk, t: T) -> Val {
        val(self.b.append_block_param(blk(b), ty(t)))
    }
    fn switch_to_block(&mut self, b: Blk) {
        self.b.switch_to_block(blk(b));
    }
    fn seal_block(&mut self, b: Blk) {
        self.b.seal_block(blk(b));
    }
    fn current_block(&self) -> Option<Blk> {
        self.b.current_block().map(|b| Blk(b.as_u32()))
    }
    fn set_cold_block(&mut self, b: Blk) {
        self.b.set_cold_block(blk(b));
    }
    fn is_cold(&self, b: Blk) -> bool {
        self.b.func.layout.is_cold(blk(b))
    }
    fn jump(&mut self, b: Blk, xs: &[Val]) {
        self.b.ins().jump(blk(b), &args(xs));
    }
    fn brif(&mut self, c: Val, t: Blk, ta: &[Val], f: Blk, fa: &[Val]) {
        self.b.ins().brif(v(c), blk(t), &args(ta), blk(f), &args(fa));
    }
    fn switch(&mut self, x: Val, arms: &[(u128, Blk)], default: Blk) {
        let mut s = Switch::new();
        for (k, b) in arms {
            s.set_entry(*k, blk(*b));
        }
        s.emit(&mut self.b, v(x), blk(default));
    }
    fn ret(&mut self, x: Val) {
        self.b.ins().return_(&[v(x)]);
    }

    fn declare_var(&mut self, t: T) -> Var {
        Var(self.b.declare_var(ty(t)).as_u32())
    }
    fn def_var(&mut self, x: Var, y: Val) {
        self.b.def_var(Variable::from_u32(x.0), v(y));
    }
    fn use_var(&mut self, x: Var) -> Val {
        val(self.b.use_var(Variable::from_u32(x.0)))
    }

    fn set_srcloc(&mut self, loc: u32) {
        self.b.set_srcloc(ir::SourceLoc::new(loc));
    }
    fn num_insts(&self) -> usize {
        self.b.func.dfg.num_insts()
    }
    fn num_blocks(&self) -> usize {
        self.b.func.dfg.num_blocks()
    }
    fn clean_since(&self, cur: Blk, from: Blk, insts: usize, blocks: usize) -> bool {
        let (cur, from) = (blk(cur), blk(from));
        let func = &*self.b.func;
        let mine = |b: ir::Block| b == from || b.as_u32() as usize >= blocks;
        // Who jumps where, among the blocks made since.
        let mut preds: std::collections::HashMap<ir::Block, Vec<ir::Block>> = std::collections::HashMap::new();
        for b in func.layout.blocks().filter(|b| mine(*b)) {
            let Some(last) = func.layout.last_inst(b) else { continue };
            for d in func.dfg.insts[last].branch_destination(&func.dfg.jump_tables, &func.dfg.exception_tables) {
                preds.entry(d.block(&func.dfg.value_lists)).or_default().push(b);
            }
        }
        let mut seen = vec![cur];
        let mut work = vec![cur];
        while let Some(b) = work.pop() {
            if !mine(b) {
                return false;
            }
            for inst in func.layout.block_insts(b) {
                if b == from && (inst.as_u32() as usize) < insts {
                    continue;
                }
                let op = func.dfg.insts[inst].opcode();
                if op.can_store() || op.is_call() {
                    return false;
                }
            }
            if b == from {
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
}
