//! Units as shader code (SPEC 7.1): a unit and the units it calls written
//! as WGSL functions that give, bit for bit, what the Rust functions give.
//!
//! A unit is a pure function of its arguments, so it can be made where the
//! host has it made a million times at once: a pixel's colour from a
//! rasteriser's inputs, a scan-out filter. The description is one; the
//! generated Rust is what the reference runs, and this is what a host's
//! graphics processor runs.
//!
//! What is written: integers of up to 32 bits (an unsigned one is a `u32`
//! kept below its width, a signed one an `i32` kept sign-extended, as the
//! Rust keeps them in their native types), `bool`s, enums (their values, as
//! `u32`s), bundles and tuples (structs), arrays, and a unit's statements.
//! What is not: a wider integer (WGSL has none of 64 bits), a union. A unit
//! that needs one is refused, with what it needed.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use machine_sema::builtins::Builtin;
use machine_sema::hir::{self, ArmBody, Block, Expr, ExprKind as H, LetTarget, Local, Pat, Stmt, StmtKind as S};
use machine_sema::program::Program;
use machine_sema::ty::Ty;
use machine_syntax::ast::{BinaryOp, UnaryOp};

use super::{ident, GenError};

type R<T> = Result<T, GenError>;

/// One word of a unit's arguments or of what it returns, as the checking
/// shader and the Rust test pass it: its width, whether it is signed, a
/// `bool`, or one of an enum's values.
#[derive(Clone, Debug)]
pub struct Word {
    /// How the Rust reaches it from the value (`.0`, `.result`; empty for
    /// the value itself), and the WGSL likewise.
    pub rust_path: String,
    pub wgsl_path: String,
    pub bits: u32,
    pub signed: bool,
    pub boolean: bool,
    /// An enum's values (an argument is one of them).
    pub values: Vec<i128>,
}

/// A unit written: its function's name (the Rust's and the WGSL's are the
/// same), its arguments and what it returns, word by word.
#[derive(Clone, Debug)]
pub struct Written {
    pub name: String,
    /// The arguments' words, all in a row.
    pub params: Vec<Word>,
    /// Each argument made of them, as WGSL and as Rust: `#3` stands for
    /// the fourth word.
    pub args: Vec<(String, String)>,
    pub returns: Vec<Word>,
}

pub struct Shader {
    pub wgsl: String,
    pub units: Vec<Written>,
}

/// A model fn written as a kernel (SPEC 12.4): a compute shader that
/// makes it for every element of a grid, reading the component's state
/// and memories as a host hands them over.
pub struct Kernel {
    pub wgsl: String,
    pub component: String,
    pub function: String,
    /// The state the kernel reads, word by word, as Rust reaches each
    /// from the component (`.seq[4]`): what the host puts in `st` after
    /// the grid's width and height.
    pub state: Vec<Word>,
    /// The memories it reads, in the order of their bindings (from 2).
    pub mems: Vec<String>,
    /// For each, which of the component's versioned memories it is (the
    /// `memo fn`s' bookkeeping, which notes every write by blocks of 64
    /// cells): what lets a host that makes the kernel later know which
    /// blocks changed between two invocations. None: not versioned.
    pub versions: Vec<Option<usize>>,
    /// Every state it reads is versioned too: while the component's count
    /// of versions stands, nothing the kernel reads has changed.
    pub state_versioned: bool,
}

struct Gen<'a> {
    prog: &'a Program,
    hir: &'a hir::Hir,
    /// The component whose model fns are being written (a kernel), the
    /// model fns reached, the state read (its index, where its words
    /// start) and the memories.
    comp: Option<&'a hir::ComponentInfo>,
    fns: Vec<u32>,
    kstate: Vec<(u32, usize)>,
    kwords: Vec<Word>,
    kmems: Vec<u32>,
    /// Tuple types met, each a struct.
    tuples: Vec<(Ty, String)>,
    bundles: BTreeMap<String, String>,
    /// Statements hoisted before the expression being written, innermost
    /// scope last.
    scopes: Vec<String>,
    temps: u32,
    unit: String,
}

/// The helpers every shader starts with: shifts by any amount, as the
/// description has them (an amount of the width or more leaves nothing).
const PRELUDE: &str = "\
fn shl_u(a: u32, b: u32) -> u32 { if (b >= 32u) { return 0u; } return a << b; }
fn shr_u(a: u32, b: u32) -> u32 { if (b >= 32u) { return 0u; } return a >> b; }
fn shl_i(a: i32, b: u32) -> i32 { if (b >= 32u) { return 0i; } return a << b; }
fn shr_i(a: i32, b: u32) -> i32 { return a >> min(b, 31u); }
";

/// The units named (`Name`, or `Name<8>` for an instance of a generic one)
/// and all they call, as WGSL.
pub fn generate(prog: &Program, hir: &hir::Hir, names: &[String]) -> R<Shader> {
    let mut g = Gen { prog, hir, comp: None, fns: Vec::new(), kstate: Vec::new(), kwords: Vec::new(), kmems: Vec::new(), tuples: Vec::new(), bundles: BTreeMap::new(), scopes: Vec::new(), temps: 0, unit: String::new() };
    let mut roots = Vec::new();
    for n in names {
        let (base, args) = match n.split_once('<') {
            Some((b, rest)) => {
                let a: Result<Vec<i128>, _> = rest.trim_end_matches('>').split(',').map(|x| x.trim().parse::<i128>()).collect();
                (b, Some(a.map_err(|_| GenError::new(format!("`{n}`: a unit's arguments are numbers")))?))
            }
            None => (n.as_str(), None),
        };
        let found: Vec<usize> = hir.units.iter().enumerate().filter(|(_, u)| prog.item_name(u.def) == base && args.as_ref().is_none_or(|a| *a == u.args)).map(|(i, _)| i).collect();
        match found.as_slice() {
            [] => return Err(GenError::new(format!("no unit `{n}` (a generic unit is written where something calls it: name the instance, `{base}<8>`)"))),
            [i] => roots.push(*i),
            _ => return Err(GenError::new(format!("`{n}` names several instances: say which (`{base}<8>`)"))),
        }
    }
    // Every unit reached, callees before callers.
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    fn visit(hir: &hir::Hir, i: usize, seen: &mut HashSet<usize>, order: &mut Vec<usize>) {
        if !seen.insert(i) {
            return;
        }
        let mut calls = Vec::new();
        hir::visit_block(&hir.units[i].body, &mut |_| {}, &mut |x| {
            if let H::Call(c, _) = &x.kind {
                calls.push(c.0 as usize);
            }
        });
        for c in calls {
            visit(hir, c, seen, order);
        }
        order.push(i);
    }
    for r in &roots {
        visit(hir, *r, &mut seen, &mut order);
    }
    let mut fns = String::new();
    for i in &order {
        fns.push_str(&g.unit(*i)?);
    }
    let mut out = String::from("// Generated by `machine shader`: units as WGSL (SPEC 7.1). Not to be edited.\n");
    out.push_str(PRELUDE);
    for (ty, name) in g.tuples.clone() {
        let Ty::Tuple(items) = &ty else { unreachable!() };
        let mut s = format!("struct {name} {{\n");
        for (k, (_, t)) in items.iter().enumerate() {
            let _ = writeln!(s, "    f{k}: {},", g.wty(t)?);
        }
        s.push_str("}\n");
        out.push_str(&s);
    }
    for s in g.bundles.values() {
        out.push_str(s);
    }
    out.push_str(&fns);
    let mut units = Vec::new();
    for r in &roots {
        units.push(g.written(*r)?);
    }
    Ok(Shader { wgsl: out, units })
}

/// A compute shader that makes each unit over a buffer of arguments: the
/// units, and for each an entry `check_<name>` that reads its arguments'
/// words from `inp` (so many a call) and writes what it returns to `outp`.
pub fn checking(sh: &Shader) -> String {
    let mut s = sh.wgsl.clone();
    s.push_str("@group(0) @binding(0) var<storage, read> inp: array<u32>;\n@group(0) @binding(1) var<storage, read_write> outp: array<u32>;\n");
    for u in &sh.units {
        let (k, r) = (u.params.len().max(1), u.returns.len());
        let word = |i: usize, w: &Word| {
            let x = format!("inp[i * {k}u + {i}u]");
            if w.boolean {
                format!("({x} != 0u)")
            } else if w.signed {
                format!("bitcast<i32>({x})")
            } else {
                x
            }
        };
        let args: Vec<String> = u.args.iter().map(|(w, _)| fill(w, &|i| word(i, &u.params[i]))).collect();
        let _ = writeln!(s, "@compute @workgroup_size(64)\nfn check_{}(@builtin(global_invocation_id) g: vec3<u32>) {{\n    let i = g.x;\n    if (i >= arrayLength(&inp) / {k}u) {{ return; }}\n    let v = {}({});", u.name, u.name, args.join(", "));
        for (j, w) in u.returns.iter().enumerate() {
            let x = format!("v{}", w.wgsl_path);
            let x = if w.boolean { format!("u32({x})") } else if w.signed { format!("bitcast<u32>({x})") } else { x };
            let _ = writeln!(s, "    outp[i * {r}u + {j}u] = {x};");
        }
        s.push_str("}\n");
    }
    s
}

/// A Rust test for the crate that holds the same units (`crate_name`): it
/// makes each over arguments it draws (the corners of each, then so many
/// at random) and writes them and what came back to `SHADER_VECTORS`, for
/// the shader's results to be compared with.
pub fn vectors_test(sh: &Shader, crate_name: &str, count: usize) -> String {
    let mut s = format!("//! Generated by `machine shader --check`: the units' results as the Rust gives them.\nuse {crate_name}::*;\n\nfn next(x: &mut u64) -> u64 {{ *x ^= *x << 13; *x ^= *x >> 7; *x ^= *x << 17; *x }}\n\n#[test]\nfn shader_vectors() {{\n    std::panic::set_hook(Box::new(|_| {{}}));\n    let mut out = String::from(\"[\");\n    let mut seed = 0x9E3779B97F4A7C15u64;\n");
    for (n, u) in sh.units.iter().enumerate() {
        let k = u.params.len();
        let _ = writeln!(s, "    {{\n        let mut inputs: Vec<u32> = Vec::new();\n        let mut outputs: Vec<u32> = Vec::new();\n        let mut skipped = 0u32;\n        for n in 0..{}usize {{\n            let mut a = [0u32; {}];", count + 3, k.max(1));
        for (i, w) in u.params.iter().enumerate() {
            // (The first three calls: every argument at its least, its most, and alternating.)
            if !w.values.is_empty() {
                let vals: Vec<String> = w.values.iter().map(|v| format!("{v}u32")).collect();
                let _ = writeln!(s, "            {{ let vs = [{}]; a[{i}] = vs[(if n < 3 {{ n as u64 }} else {{ next(&mut seed) }} % vs.len() as u64) as usize]; }}", vals.join(", "));
            } else {
                let mask: u64 = if w.bits >= 32 { 0xFFFF_FFFF } else { (1u64 << w.bits) - 1 };
                let _ = writeln!(s, "            {{ let r = match n {{ 0 => 0, 1 => {mask:#x}, 2 => 0x5555_5555_5555_5555u64 & {mask:#x}, _ => next(&mut seed) & {mask:#x} }}; a[{i}] = {}; }}", if w.signed && w.bits < 32 { format!("(((r as u32) << {0}) as i32 >> {0}) as u32", 32 - w.bits) } else { "r as u32".to_string() });
            }
        }
        let word = |i: usize, w: &Word| if w.boolean { format!("(a[{i}] != 0)") } else if w.signed { format!("((a[{i}] as i32) as _)") } else { format!("(a[{i}] as _)") };
        let args: Vec<String> = u.args.iter().map(|(_, r)| fill(r, &|i| word(i, &u.params[i]))).collect();
        // (Arguments a unit does not take, an index past its table's end,
        // stop the Rust; the shader does not stop. Such a call is left out.)
        let _ = writeln!(s, "            let Ok(v) = std::panic::catch_unwind(|| {}({})) else {{ skipped += 1; continue; }};\n            inputs.extend_from_slice(&a[..{}]);", u.name, args.join(", "), k.max(1));
        for w in &u.returns {
            let x = format!("v{}", w.rust_path);
            let _ = writeln!(s, "            outputs.push({});", if w.boolean { format!("{x} as u32") } else if w.signed { format!("({x} as i32) as u32") } else { format!("{x} as u32") });
        }
        let _ = writeln!(s, "        }}\n        out.push_str(&format!(\"{}{{{{\\\"unit\\\":\\\"{}\\\",\\\"k\\\":{},\\\"r\\\":{},\\\"skipped\\\":{{}},\\\"inputs\\\":{{:?}},\\\"outputs\\\":{{:?}}}}}}\", skipped, inputs, outputs));\n    }}", if n > 0 { "," } else { "" }, u.name, k.max(1), u.returns.len());
    }
    s.push_str("    out.push(']');\n    std::fs::write(std::env::var(\"SHADER_VECTORS\").expect(\"SHADER_VECTORS: where to write\"), out).unwrap();\n}\n");
    s
}

impl Gen<'_> {
    fn model(&self) -> R<&'_ hir::ModelBody> {
        self.comp.and_then(|c| c.model.as_ref()).ok_or_else(|| GenError::new(format!("unit `{}`: a component's state (a unit touches none): not written as shader code", self.unit)))
    }

    /// Where state `i`'s words start among those the kernel reads.
    fn state_at(&mut self, i: u32) -> R<usize> {
        if let Some((_, off)) = self.kstate.iter().find(|(s, _)| *s == i) {
            return Ok(*off);
        }
        let st = self.model()?.states[i as usize].clone();
        let off = self.kwords.len();
        let mut w = Vec::new();
        self.words(&st.ty, &format!(".{}", ident(&st.name)), "", &mut w)?;
        self.kwords.extend(w);
        self.kstate.push((i, off));
        Ok(off)
    }

    /// A model fn, as a unit is written.
    fn model_fn(&mut self, i: u32) -> R<String> {
        let f = self.model()?.fns[i as usize].clone();
        self.unit = format!("{}.{}", self.comp.map_or("", |c| c.name.as_str()), f.name);
        let mut params = Vec::new();
        for p in &f.params {
            let t = self.wty(&f.locals[*p as usize].ty)?;
            params.push(format!("{}: {t}", self.local(&f.locals, *p)));
        }
        if matches!(f.ret, Ty::Unit) {
            return self.no("a fn that returns nothing (a kernel's fns are made for their values)");
        }
        let ret = self.wty(&f.ret)?;
        self.temps = 0;
        self.scopes.push(String::new());
        let r = self.block_into(&f.locals, &f.body, None);
        let body = self.scopes.pop().unwrap();
        r?;
        let tail = if matches!(f.body.stmts.last().map(|s| &s.kind), Some(S::Return(_))) { String::new() } else { format!("return {ret}();\n") };
        Ok(format!("fn fn_{}({}) -> {ret} {{\n{body}{tail}}}\n", wident(&f.name), params.join(", ")))
    }

    fn no<T>(&self, what: impl std::fmt::Display) -> R<T> {
        Err(GenError::new(format!("unit `{}`: {what}: not written as shader code", self.unit)))
    }

    fn fn_name(&self, i: usize) -> String {
        let u = &self.hir.units[i];
        let mut name = format!("unit_{}", ident(&self.prog.item_name(u.def)));
        for a in &u.args {
            let _ = write!(name, "_{a}");
        }
        name
    }

    /// A type's WGSL.
    fn wty(&mut self, ty: &Ty) -> R<String> {
        Ok(match ty {
            Ty::UInt(n) if *n <= 32 => "u32".into(),
            Ty::SInt(n) if *n <= 32 => "i32".into(),
            Ty::UInt(n) | Ty::SInt(n) => return self.no(format!("an integer of {n} bits (32 at most)")),
            Ty::Bool => "bool".into(),
            Ty::Enum(_) => "u32".into(),
            Ty::Const(v) => (if *v < 0 { "i32" } else { "u32" }).into(),
            Ty::Bundle(d) => {
                let b = self.hir.bundles.iter().find(|b| b.def == *d).ok_or_else(|| GenError::new("a bundle not resolved"))?;
                let name = format!("B_{}", ident(&b.name));
                if !self.bundles.contains_key(&name) {
                    self.bundles.insert(name.clone(), String::new());
                    let mut s = format!("struct {name} {{\n");
                    for f in &b.fields {
                        let t = self.wty(&f.ty)?;
                        let _ = writeln!(s, "    {}: {t},", wident(&f.name));
                    }
                    s.push_str("}\n");
                    self.bundles.insert(name.clone(), s);
                }
                name
            }
            Ty::Tuple(_) => match self.tuples.iter().find(|(t, _)| t == ty) {
                Some((_, n)) => n.clone(),
                None => {
                    let Ty::Tuple(items) = ty else { unreachable!() };
                    for (_, t) in items {
                        self.wty(t)?;
                    }
                    let n = format!("T{}", self.tuples.len());
                    self.tuples.push((ty.clone(), n.clone()));
                    n
                }
            },
            Ty::Array(t, n) => format!("array<{}, {n}>", self.wty(t)?),
            other => return self.no(format!("a value of type {other:?}")),
        })
    }

    /// Bits, and whether signed, of an integer-like type.
    fn shape(&self, ty: &Ty) -> Option<(u32, bool)> {
        match ty {
            Ty::UInt(n) => Some((*n, false)),
            Ty::SInt(n) => Some((*n, true)),
            Ty::Enum(d) => self.hir.enums.iter().find(|e| e.def == *d).map(|e| (e.width, false)),
            Ty::Bool => Some((1, false)),
            Ty::Const(v) => Some((32, *v < 0)),
            _ => None,
        }
    }

    fn lit(v: i128, signed: bool) -> String {
        if signed {
            // (The least `i32` has no literal of its own.)
            if v == i32::MIN as i128 { "(-2147483647i - 1i)".into() } else if v < 0 { format!("({v}i)") } else { format!("{v}i") }
        } else {
            format!("{}u", (v as u128) & 0xFFFF_FFFF)
        }
    }

    /// Normalise to the declared width.
    fn fix(&self, text: String, ty: &Ty) -> String {
        match ty {
            Ty::UInt(n) if *n < 32 => format!("(({text}) & {}u)", (1u64 << n) - 1),
            Ty::SInt(n) if *n < 32 => format!("((({text}) << {0}u) >> {0}u)", 32 - n),
            _ => text,
        }
    }

    fn temp(&mut self, ty: &Ty) -> R<String> {
        self.temps += 1;
        let name = format!("t{}", self.temps);
        let t = self.wty(ty)?;
        let _ = writeln!(self.scopes.last_mut().unwrap(), "var {name}: {t};");
        Ok(name)
    }

    fn emit(&mut self, s: impl AsRef<str>) {
        let top = self.scopes.last_mut().unwrap();
        top.push_str(s.as_ref());
        top.push('\n');
    }

    /// `f`'s statements, as a braced block.
    fn scoped(&mut self, f: impl FnOnce(&mut Self) -> R<()>) -> R<String> {
        self.scopes.push(String::new());
        let r = f(self);
        let body = self.scopes.pop().unwrap();
        r?;
        Ok(format!("{{\n{body}}}"))
    }

    fn local(&self, locals: &[Local], id: hir::LocalId) -> String {
        format!("l{}_{}", id, wident(&locals[id as usize].name))
    }

    /// The value as a `u32` of its bits.
    fn bits(&mut self, l: &[Local], e: &Expr) -> R<String> {
        let x = self.expr(l, e)?;
        Ok(match self.shape(&e.ty) {
            Some((_, true)) => format!("bitcast<u32>({x})"),
            Some(_) if matches!(e.ty, Ty::Bool) => format!("u32({x})"),
            Some(_) => x,
            None => return self.no("the bits of a value that is no integer"),
        })
    }

    fn expr(&mut self, l: &[Local], e: &Expr) -> R<String> {
        // (A compile-time integer is its value.)
        if let Ty::Const(v) = &e.ty {
            return Ok(Self::lit(*v, *v < 0));
        }
        Ok(match &e.kind {
            H::Int(v) => match &e.ty {
                Ty::Bool => (if *v != 0 { "true" } else { "false" }).to_string(),
                t => {
                    let (_, signed) = self.shape(t).ok_or_else(|| GenError::new("an integer literal of no integer type"))?;
                    self.wty(t)?;
                    Self::lit(*v, signed)
                }
            },
            H::Bool(b) => b.to_string(),
            H::Local(id) => self.local(l, *id),
            H::Variant(d, idx) => {
                let en = self.hir.enums.iter().find(|x| x.def == *d).ok_or_else(|| GenError::new("an enum not resolved"))?;
                Self::lit(en.variants[*idx as usize].1, false)
            }
            H::Unary(op, a) => {
                let at = self.expr(l, a)?;
                match op {
                    UnaryOp::Not => format!("(!{at})"),
                    UnaryOp::BitNot if matches!(e.ty, Ty::Bool) => format!("(!{at})"),
                    UnaryOp::BitNot => self.fix(format!("(~{at})"), &e.ty),
                    UnaryOp::Neg => self.fix(format!("(-{at})"), &e.ty),
                }
            }
            H::Binary(op, a, b) => self.binary(l, *op, a, b, &e.ty)?,
            H::Ternary(c, a, b) => {
                let t = self.temp(&e.ty)?;
                let c = self.expr(l, c)?;
                let (a, b) = ((**a).clone(), (**b).clone());
                let then = self.scoped(|g| { let v = g.expr(l, &a)?; g.emit(format!("{t} = {v};")); Ok(()) })?;
                let other = self.scoped(|g| { let v = g.expr(l, &b)?; g.emit(format!("{t} = {v};")); Ok(()) })?;
                self.emit(format!("if ({c}) {then} else {other}"));
                t
            }
            H::Cast(inner) => self.cast(l, inner, &e.ty)?,
            H::Field(base, i) => {
                let Ty::Bundle(d) = &base.ty else { return self.no("a field of what is no bundle") };
                let name = self.hir.bundles.iter().find(|b| b.def == *d).map(|b| b.fields[*i as usize].name.clone()).ok_or_else(|| GenError::new("a bundle not resolved"))?;
                format!("{}.{}", self.expr(l, base)?, wident(&name))
            }
            H::TupleField(base, i) => format!("{}.f{i}", self.expr(l, base)?),
            H::State(_, i) => {
                let off = self.state_at(*i)?;
                let ty = self.model()?.states[*i as usize].ty.clone();
                let (w, _) = self.made(&ty, &mut Vec::new())?;
                let words = self.kwords.clone();
                fill(&w, &|n| st_word(off + n, &words[off + n]))
            }
            H::ModelFnCall(i, args) => {
                if !self.fns.contains(i) {
                    self.fns.push(*i);
                }
                let name = format!("fn_{}", wident(&self.model()?.fns[*i as usize].name));
                let mut a = Vec::new();
                for x in args {
                    a.push(self.expr(l, x)?);
                }
                format!("{name}({})", a.join(", "))
            }
            // (A memory's element, where the host keeps it; a state's, among its words.)
            H::Index(base, idx) if matches!(base.kind, H::ModelMem(..)) => {
                let H::ModelMem(_, mi) = base.kind else { unreachable!() };
                if !self.kmems.contains(&mi) {
                    self.kmems.push(mi);
                }
                let m = self.model()?.mems[mi as usize].clone();
                let i = self.bits(l, idx)?;
                let x = format!("mem_{}[{i}]", wident(&m.name));
                match self.shape(&m.elem) {
                    Some(_) if matches!(m.elem, Ty::Bool) => format!("({x} != 0u)"),
                    Some((_, true)) => format!("bitcast<i32>({x})"),
                    Some(_) => x,
                    None => return self.no("a memory whose elements are no integers"),
                }
            }
            H::Index(base, idx) if matches!((&base.kind, &base.ty), (H::State(..), Ty::Array(t, _)) if self.shape(t).is_some()) => {
                let H::State(_, si) = base.kind else { unreachable!() };
                let off = self.state_at(si)?;
                let i = self.bits(l, idx)?;
                let w = self.kwords[off].clone();
                st_word_at(&format!("{off}u + {i}"), &w)
            }
            H::Index(base, idx) => match &base.ty {
                Ty::Array(..) => {
                    // (An array is indexed where it is kept: a value made on
                    // the way is kept first.)
                    let b = match &base.kind {
                        H::Local(id) => self.local(l, *id),
                        _ => {
                            let t = self.temp(&base.ty)?;
                            let v = self.expr(l, base)?;
                            self.emit(format!("{t} = {v};"));
                            t
                        }
                    };
                    let i = self.bits(l, idx)?;
                    format!("{b}[{i}]")
                }
                _ => {
                    let b = self.bits(l, base)?;
                    let i = self.bits(l, idx)?;
                    format!("(shr_u({b}, {i}) & 1u)")
                }
            },
            H::Slice(base, hi, lo) => {
                let b = self.bits(l, base)?;
                let width = hi - lo + 1;
                let mask = if width >= 32 { u32::MAX } else { (1u32 << width) - 1 };
                let v = format!("(({b} >> {lo}u) & {mask}u)");
                match self.shape(&e.ty) {
                    Some((_, true)) => self.fix(format!("bitcast<i32>({v})"), &e.ty),
                    _ => v,
                }
            }
            H::Call(inst, args) => {
                let name = self.fn_name(inst.0 as usize);
                let mut a = Vec::new();
                for x in args {
                    a.push(self.expr(l, x)?);
                }
                format!("{name}({})", a.join(", "))
            }
            H::Builtin(b, args) => self.builtin(l, *b, args, &e.ty)?,
            H::BundleLit(_, fields) => {
                let t = self.wty(&e.ty)?;
                let mut a = Vec::new();
                for x in fields {
                    a.push(self.expr(l, x)?);
                }
                format!("{t}({})", a.join(", "))
            }
            H::Tuple(items) => {
                let t = self.wty(&e.ty)?;
                let mut a = Vec::new();
                for x in items {
                    a.push(self.expr(l, x)?);
                }
                format!("{t}({})", a.join(", "))
            }
            H::Array(items) => {
                let t = self.wty(&e.ty)?;
                let mut a = Vec::new();
                for x in items {
                    a.push(self.expr(l, x)?);
                }
                format!("{t}({})", a.join(", "))
            }
            H::ArrayRepeat(v, n) => {
                if *n > 4096 {
                    return self.no(format!("an array of {n} of one value"));
                }
                let t = self.wty(&e.ty)?;
                let x = self.expr(l, v)?;
                format!("{t}({})", vec![x; *n as usize].join(", "))
            }
            H::Match(scrut, arms) => {
                let t = if matches!(e.ty, Ty::Unit | Ty::Never) { None } else { Some(self.temp(&e.ty)?) };
                self.matched(l, scrut, arms, t.as_deref())?;
                t.unwrap_or_default()
            }
            H::If(c, then_b, else_e) => {
                let t = if matches!(e.ty, Ty::Unit | Ty::Never) { None } else { Some(self.temp(&e.ty)?) };
                let c = self.expr(l, c)?;
                let (tb, t2) = (then_b.clone(), t.clone());
                let then = self.scoped(|g| g.block_into(l, &tb, t2.as_deref()))?;
                match else_e {
                    Some(el) => {
                        let (el, t2) = ((**el).clone(), t.clone());
                        let other = self.scoped(|g| g.into(l, &el, t2.as_deref()))?;
                        self.emit(format!("if ({c}) {then} else {other}"));
                    }
                    None => self.emit(format!("if ({c}) {then}")),
                }
                t.unwrap_or_default()
            }
            H::Block(b) => {
                let t = if matches!(e.ty, Ty::Unit | Ty::Never) { None } else { Some(self.temp(&e.ty)?) };
                let (b, t2) = (b.clone(), t.clone());
                let body = self.scoped(|g| g.block_into(l, &b, t2.as_deref()))?;
                self.emit(body);
                t.unwrap_or_default()
            }
            other => return self.no(format!("{}", kind_name(other))),
        })
    }

    /// The expression's value into `to` (nothing kept where it has none).
    fn into(&mut self, l: &[Local], e: &Expr, to: Option<&str>) -> R<()> {
        let v = self.expr(l, e)?;
        match to {
            Some(t) if !matches!(e.ty, Ty::Unit | Ty::Never) && !v.is_empty() => self.emit(format!("{t} = {v};")),
            _ => {}
        }
        Ok(())
    }

    /// A block's statements, its last expression's value into `to`.
    fn block_into(&mut self, l: &[Local], b: &Block, to: Option<&str>) -> R<()> {
        let n = b.stmts.len();
        for (i, st) in b.stmts.iter().enumerate() {
            match &st.kind {
                S::Expr(e) if i + 1 == n && to.is_some() => self.into(l, e, to)?,
                _ => self.stmt(l, st)?,
            }
        }
        Ok(())
    }

    fn matched(&mut self, l: &[Local], scrut: &Expr, arms: &[hir::Arm], to: Option<&str>) -> R<()> {
        self.temps += 1;
        let s = format!("m{}", self.temps);
        let v = self.expr(l, scrut)?;
        self.emit(format!("let {s} = {v};"));
        let signed = self.shape(&scrut.ty).is_some_and(|x| x.1);
        let en = match &scrut.ty {
            Ty::Enum(d) => self.hir.enums.iter().find(|x| x.def == *d),
            _ => None,
        };
        let mut chain = String::new();
        let mut closed = false;
        for (k, arm) in arms.iter().enumerate() {
            let mut conds = Vec::new();
            let mut any = false;
            for p in &arm.patterns {
                match p {
                    Pat::Wildcard => any = true,
                    Pat::Value(v) if matches!(scrut.ty, Ty::Bool) => conds.push(if *v != 0 { s.clone() } else { format!("(!{s})") }),
                    Pat::Value(v) => conds.push(format!("({s} == {})", Self::lit(*v, signed))),
                    Pat::Range(a, b) => conds.push(format!("({s} >= {} && {s} <= {})", Self::lit(*a, signed), Self::lit(*b, signed))),
                    Pat::Variant(i) => conds.push(format!("({s} == {})", Self::lit(en.ok_or_else(|| GenError::new("a variant of no enum"))?.variants[*i as usize].1, false))),
                    Pat::Bool(b) => conds.push(if *b { s.clone() } else { format!("(!{s})") }),
                }
            }
            let (body, to2) = (arm.body.clone(), to.map(str::to_string));
            let block = self.scoped(|g| match &body {
                ArmBody::Expr(x) => g.into(l, x, to2.as_deref()),
                ArmBody::Block(b) => g.block_into(l, b, to2.as_deref()),
            })?;
            if k > 0 {
                chain.push_str(" else ");
            }
            if any {
                chain.push_str(&block);
                closed = true;
                break;
            }
            let _ = write!(chain, "if ({}) {block}", conds.join(" || "));
        }
        let _ = closed;
        self.emit(chain);
        Ok(())
    }

    fn binary(&mut self, l: &[Local], op: BinaryOp, a: &Expr, b: &Expr, ty: &Ty) -> R<String> {
        use BinaryOp::*;
        // (A compile-time operand takes the other's kind.)
        let signed = [a, b].iter().find(|x| !matches!(x.ty, Ty::Const(_))).and_then(|x| self.shape(&x.ty)).is_some_and(|s| s.1);
        let side = |g: &mut Self, x: &Expr| -> R<String> {
            match &x.ty {
                Ty::Const(v) => Ok(Self::lit(*v, signed)),
                _ => g.expr(l, x),
            }
        };
        if matches!(op, Shl | Shr) {
            let at = self.expr(l, a)?;
            let bt = self.bits(l, b)?;
            let s = self.shape(&a.ty).is_some_and(|s| s.1);
            return Ok(match (op, s) {
                (Shl, false) => self.fix(format!("shl_u({at}, {bt})"), ty),
                (Shl, true) => self.fix(format!("shl_i({at}, {bt})"), ty),
                (_, false) => format!("shr_u({at}, {bt})"),
                (_, true) => format!("shr_i({at}, {bt})"),
            });
        }
        let at = side(self, a)?;
        let bt = side(self, b)?;
        let boolean = matches!(a.ty, Ty::Bool);
        Ok(match op {
            Add => self.fix(format!("({at} + {bt})"), ty),
            Sub => self.fix(format!("({at} - {bt})"), ty),
            Mul => self.fix(format!("({at} * {bt})"), ty),
            Div => format!("({at} / {bt})"),
            Rem => format!("({at} % {bt})"),
            BitAnd if boolean => format!("({at} && {bt})"),
            BitOr if boolean => format!("({at} || {bt})"),
            BitXor if boolean => format!("({at} != {bt})"),
            BitAnd => format!("({at} & {bt})"),
            BitOr => format!("({at} | {bt})"),
            BitXor => format!("({at} ^ {bt})"),
            Eq => format!("({at} == {bt})"),
            Ne => format!("({at} != {bt})"),
            Lt => format!("({at} < {bt})"),
            Le => format!("({at} <= {bt})"),
            Gt => format!("({at} > {bt})"),
            Ge => format!("({at} >= {bt})"),
            And => format!("({at} && {bt})"),
            Or => format!("({at} || {bt})"),
            Shl | Shr => unreachable!(),
        })
    }

    fn cast(&mut self, l: &[Local], inner: &Expr, target: &Ty) -> R<String> {
        let it = self.expr(l, inner)?;
        if &inner.ty == target {
            return Ok(it);
        }
        let (Some((_, from)), Some((_, to))) = (self.shape(&inner.ty), self.shape(target)) else {
            return self.no(format!("a cast to {target:?}"));
        };
        self.wty(target)?;
        Ok(match (&inner.ty, target) {
            (Ty::Bool, Ty::Bool) => it,
            (Ty::Bool, _) => if to { format!("i32({it})") } else { format!("u32({it})") },
            (_, Ty::Bool) => format!("({it} != {})", Self::lit(0, from)),
            _ => {
                let v = match (from, to) {
                    (false, true) => format!("bitcast<i32>({it})"),
                    (true, false) => format!("bitcast<u32>({it})"),
                    _ => it,
                };
                match target {
                    Ty::Enum(_) => v,
                    t => self.fix(v, t),
                }
            }
        })
    }

    fn builtin(&mut self, l: &[Local], b: Builtin, args: &[Expr], ty: &Ty) -> R<String> {
        let out = |g: &Self, v: String| match g.shape(ty) {
            Some((_, true)) => format!("bitcast<i32>({v})"),
            _ => v,
        };
        Ok(match b {
            Builtin::Parity => {
                let a = self.bits(l, &args[0])?;
                out(self, format!("(countOneBits({a}) & 1u)"))
            }
            Builtin::Popcount => {
                let a = self.bits(l, &args[0])?;
                out(self, format!("countOneBits({a})"))
            }
            Builtin::Clz => {
                let (n, _) = self.shape(&args[0].ty).ok_or_else(|| GenError::new("clz of no integer"))?;
                let a = self.bits(l, &args[0])?;
                out(self, format!("(countLeadingZeros({a}) - {}u)", 32 - n))
            }
            Builtin::Ctz => {
                let (n, _) = self.shape(&args[0].ty).ok_or_else(|| GenError::new("ctz of no integer"))?;
                let a = self.bits(l, &args[0])?;
                out(self, format!("min(countTrailingZeros({a}), {n}u)"))
            }
            Builtin::Concat => {
                let mut shift = 0u32;
                let mut parts = Vec::new();
                for x in args.iter().rev() {
                    let (n, _) = self.shape(&x.ty).ok_or_else(|| GenError::new("a part that is no integer"))?;
                    let v = self.bits(l, x)?;
                    let m = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
                    parts.push(format!("(({v} & {m}u) << {shift}u)"));
                    shift += n;
                }
                out(self, format!("({})", parts.join(" | ")))
            }
            Builtin::Replicate => {
                let (n, _) = self.shape(&args[0].ty).ok_or_else(|| GenError::new("a part that is no integer"))?;
                let H::Int(count) = args[1].kind else { return self.no("a count that is no number") };
                let v = self.bits(l, &args[0])?;
                let m = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
                let parts: Vec<String> = (0..count).map(|i| format!("(({v} & {m}u) << {}u)", i as u32 * n)).collect();
                out(self, format!("({})", parts.join(" | ")))
            }
            // (What a description asserts, a shader does not stop for.)
            Builtin::Assert | Builtin::Unreachable => String::new(),
            other => return self.no(format!("`{other:?}`")),
        })
    }

    /// Where a value is put: a local, a field or an element of one.
    fn place(&mut self, l: &[Local], e: &Expr) -> R<String> {
        Ok(match &e.kind {
            H::Local(id) => self.local(l, *id),
            H::Field(base, i) => {
                let Ty::Bundle(d) = &base.ty else { return self.no("a field of what is no bundle") };
                let name = self.hir.bundles.iter().find(|b| b.def == *d).map(|b| b.fields[*i as usize].name.clone()).ok_or_else(|| GenError::new("a bundle not resolved"))?;
                format!("{}.{}", self.place(l, base)?, wident(&name))
            }
            H::TupleField(base, i) => format!("{}.f{i}", self.place(l, base)?),
            H::Index(base, idx) if matches!(base.ty, Ty::Array(..)) => {
                let b = self.place(l, base)?;
                let i = self.bits(l, idx)?;
                format!("{b}[{i}]")
            }
            _ => return self.no("an assignment to that place"),
        })
    }

    fn bind(&mut self, l: &[Local], t: &LetTarget, value: Option<String>) -> R<()> {
        match t {
            LetTarget::Discard => {}
            LetTarget::Local(id) => {
                let ty = self.wty(&l[*id as usize].ty)?;
                let name = self.local(l, *id);
                match value {
                    Some(v) => self.emit(format!("var {name}: {ty} = {v};")),
                    None => self.emit(format!("var {name}: {ty};")),
                }
            }
            LetTarget::Tuple(items) => {
                let Some(v) = value else { return self.no("several names with no value") };
                for (k, it) in items.iter().enumerate() {
                    self.bind(l, it, Some(format!("{v}.f{k}")))?;
                }
            }
        }
        Ok(())
    }

    fn stmt(&mut self, l: &[Local], s: &Stmt) -> R<()> {
        match &s.kind {
            S::Let(t, None) => self.bind(l, t, None)?,
            S::Let(t, Some(e)) => {
                let v = self.expr(l, e)?;
                // (Several names: the value kept once.)
                let v = match t {
                    LetTarget::Tuple(_) => {
                        self.temps += 1;
                        let n = format!("t{}", self.temps);
                        self.emit(format!("let {n} = {v};"));
                        n
                    }
                    _ => v,
                };
                self.bind(l, t, Some(v))?;
            }
            S::Expr(e) => {
                // (Kept for what it does: an `if`, a `match`, a block.)
                let _ = self.expr(l, e)?;
            }
            S::If(c, then_b, else_s) => {
                let c = self.expr(l, c)?;
                let tb = then_b.clone();
                let then = self.scoped(|g| g.block_into(l, &tb, None))?;
                match else_s {
                    Some(el) => {
                        let el = (**el).clone();
                        let other = self.scoped(|g| g.stmt(l, &el))?;
                        self.emit(format!("if ({c}) {then} else {other}"));
                    }
                    None => self.emit(format!("if ({c}) {then}")),
                }
            }
            S::Match(scrut, arms) => self.matched(l, scrut, arms, None)?,
            S::For(id, lo, hi, body) => {
                let (_, signed) = self.shape(&l[*id as usize].ty).unwrap_or((32, false));
                let ty = if signed { "i32" } else { "u32" };
                let name = self.local(l, *id);
                let b = body.clone();
                let block = self.scoped(|g| g.block_into(l, &b, None))?;
                self.emit(format!("for (var {name}: {ty} = {}; {name} < {}; {name}++) {block}", Self::lit(*lo, signed), Self::lit(*hi, signed)));
            }
            S::While(c, body) => {
                // (The condition's own statements are made each time round.)
                let (c, b) = (c.clone(), body.clone());
                let block = self.scoped(|g| {
                    let v = g.expr(l, &c)?;
                    g.emit(format!("if (!({v})) {{ break; }}"));
                    g.block_into(l, &b, None)
                })?;
                self.emit(format!("loop {block}"));
            }
            S::Loop(body) => {
                let b = body.clone();
                let block = self.scoped(|g| g.block_into(l, &b, None))?;
                self.emit(format!("loop {block}"));
            }
            S::Break => self.emit("break;"),
            S::Continue => self.emit("continue;"),
            S::Return(Some(e)) => {
                let v = self.expr(l, e)?;
                self.emit(format!("return {v};"));
            }
            S::Return(None) => self.emit("return;"),
            S::Assign(place, value) => {
                let v = self.expr(l, value)?;
                match (&place.kind, &place.ty) {
                    // (A bit, or a run of bits, of an integer kept in a place.)
                    (H::Index(base, idx), _) if !matches!(base.ty, Ty::Array(..)) => {
                        let p = self.place(l, base)?;
                        let i = self.bits(l, idx)?;
                        let signed = self.shape(&base.ty).is_some_and(|s| s.1);
                        let (rd, wr) = if signed { (format!("bitcast<u32>({p})"), "bitcast<i32>") } else { (p.clone(), "") };
                        let vb = self.bits(l, value)?;
                        self.emit(format!("{p} = {wr}(({rd} & ~shl_u(1u, {i})) | shl_u({vb} & 1u, {i}));"));
                    }
                    (H::Slice(base, hi, lo), _) => {
                        let p = self.place(l, base)?;
                        let width = hi - lo + 1;
                        let mask = (if width >= 32 { u32::MAX } else { (1u32 << width) - 1 }) << lo;
                        let signed = self.shape(&base.ty).is_some_and(|s| s.1);
                        let (rd, wr) = if signed { (format!("bitcast<u32>({p})"), "bitcast<i32>") } else { (p.clone(), "") };
                        let vb = self.bits(l, value)?;
                        self.emit(format!("{p} = {wr}(({rd} & {}u) | (({vb} << {lo}u) & {mask}u));", !mask));
                    }
                    _ => {
                        let p = self.place(l, place)?;
                        self.emit(format!("{p} = {v};"));
                    }
                }
            }
            S::Assert(..) | S::Unreachable(_) | S::Expect(_) => {}
            other => return self.no(format!("{}", stmt_name(other))),
        }
        Ok(())
    }

    fn unit(&mut self, i: usize) -> R<String> {
        let u = &self.hir.units[i];
        self.unit = self.prog.item_name(u.def);
        let name = self.fn_name(i);
        let mut params = Vec::new();
        for p in &u.params {
            let t = self.wty(&u.locals[*p as usize].ty)?;
            params.push(format!("{}: {t}", self.local(&u.locals, *p)));
        }
        let ret = self.wty(&u.ret)?;
        self.temps = 0;
        self.scopes.push(String::new());
        let r = self.block_into(&u.locals, &u.body, None);
        let body = self.scopes.pop().unwrap();
        r?;
        // (Every way out returns; WGSL is not always shown that it does.)
        let tail = if matches!(u.body.stmts.last().map(|s| &s.kind), Some(S::Return(_))) { String::new() } else { format!("return {ret}();\n") };
        Ok(format!("fn {name}({}) -> {ret} {{\n{body}{tail}}}\n", params.join(", ")))
    }

    /// A value's words, by the paths that reach them.
    fn words(&self, ty: &Ty, rust: &str, wgsl: &str, out: &mut Vec<Word>) -> R<()> {
        match ty {
            Ty::Bool => out.push(Word { rust_path: rust.into(), wgsl_path: wgsl.into(), bits: 1, signed: false, boolean: true, values: Vec::new() }),
            Ty::UInt(n) | Ty::SInt(n) => out.push(Word { rust_path: rust.into(), wgsl_path: wgsl.into(), bits: *n, signed: matches!(ty, Ty::SInt(_)), boolean: false, values: Vec::new() }),
            Ty::Enum(d) => {
                let en = self.hir.enums.iter().find(|x| x.def == *d).ok_or_else(|| GenError::new("an enum not resolved"))?;
                out.push(Word { rust_path: rust.into(), wgsl_path: wgsl.into(), bits: en.width, signed: false, boolean: false, values: en.variants.iter().map(|v| v.1).collect() });
            }
            Ty::Tuple(items) => {
                for (k, (_, t)) in items.iter().enumerate() {
                    self.words(t, &format!("{rust}.{k}"), &format!("{wgsl}.f{k}"), out)?;
                }
            }
            Ty::Bundle(d) => {
                let b = self.hir.bundles.iter().find(|b| b.def == *d).ok_or_else(|| GenError::new("a bundle not resolved"))?;
                for f in &b.fields {
                    self.words(&f.ty, &format!("{rust}.{}", ident(&f.name)), &format!("{wgsl}.{}", wident(&f.name)), out)?;
                }
            }
            Ty::Array(t, n) if *n <= 64 => {
                for k in 0..*n {
                    self.words(t, &format!("{rust}[{k}]"), &format!("{wgsl}[{k}]"), out)?;
                }
            }
            other => return Err(GenError::new(format!("a value of type {other:?} is not passed to or from a shader's check"))),
        }
        Ok(())
    }

    /// A value of `ty` made of words (taken in a row from `words` on), as
    /// WGSL and as Rust.
    fn made(&mut self, ty: &Ty, words: &mut Vec<Word>) -> R<(String, String)> {
        Ok(match ty {
            Ty::Bool | Ty::UInt(_) | Ty::SInt(_) | Ty::Enum(_) => {
                let n = words.len();
                self.words(ty, "", "", words)?;
                (format!("#{n};"), format!("#{n};"))
            }
            Ty::Tuple(items) => {
                let t = self.wty(ty)?;
                let (mut w, mut r) = (Vec::new(), Vec::new());
                for (_, it) in items.clone() {
                    let (a, b) = self.made(&it, words)?;
                    w.push(a);
                    r.push(b);
                }
                (format!("{t}({})", w.join(", ")), format!("({},)", r.join(", ")))
            }
            Ty::Bundle(d) => {
                let t = self.wty(ty)?;
                let b = self.hir.bundles.iter().find(|b| b.def == *d).ok_or_else(|| GenError::new("a bundle not resolved"))?.clone();
                let (mut w, mut r) = (Vec::new(), Vec::new());
                for f in &b.fields {
                    let (a, c) = self.made(&f.ty, words)?;
                    w.push(a);
                    r.push(format!("{}: {c}", ident(&f.name)));
                }
                (format!("{t}({})", w.join(", ")), format!("{} {{ {} }}", ident(&b.name), r.join(", ")))
            }
            Ty::Array(t, n) if *n <= 64 => {
                let wt = self.wty(ty)?;
                let (mut w, mut r) = (Vec::new(), Vec::new());
                for _ in 0..*n {
                    let (a, b) = self.made(t, words)?;
                    w.push(a);
                    r.push(b);
                }
                (format!("{wt}({})", w.join(", ")), format!("[{}]", r.join(", ")))
            }
            other => return Err(GenError::new(format!("a value of type {other:?} is not passed to a shader's check"))),
        })
    }

    fn written(&mut self, i: usize) -> R<Written> {
        let u = self.hir.units[i].clone();
        let (mut params, mut args) = (Vec::new(), Vec::new());
        for p in &u.params {
            args.push(self.made(&u.locals[*p as usize].ty, &mut params)?);
        }
        let mut returns = Vec::new();
        self.words(&u.ret, "", "", &mut returns)?;
        Ok(Written { name: self.fn_name(i), params, args, returns })
    }
}

/// A word of the state buffer, as the value it is.
fn st_word(i: usize, w: &Word) -> String {
    st_word_at(&format!("{i}u"), w)
}
fn st_word_at(i: &str, w: &Word) -> String {
    // (The grid's width and height come first.)
    let x = format!("st[2u + {i}]");
    if w.boolean {
        format!("({x} != 0u)")
    } else if w.signed {
        format!("bitcast<i32>({x})")
    } else {
        x
    }
}

/// The kernel `Component.name` (one parameter, an element's row; its
/// elements the places in the row; a cell of one word) as a compute
/// shader that makes every element of a grid, and what a host must hand
/// it.
pub fn kernel(prog: &Program, hir: &hir::Hir, name: &str) -> R<Kernel> {
    let (cn, fname) = name.split_once('.').ok_or_else(|| GenError::new("`--kernel Component.function`"))?;
    let comp = hir.components.iter().find(|c| c.name == cn).ok_or_else(|| GenError::new(format!("no component `{cn}`")))?;
    let model = comp.model.as_ref().ok_or_else(|| GenError::new(format!("`{cn}` has no model")))?;
    // (A `kernel` of the component: its element's fn is what is written.)
    let root = model.kernels.iter().find(|k| k.name == fname).map(|k| k.element).ok_or_else(|| GenError::new(format!("`{cn}` has no `kernel {fname}`")))?;
    let fname = model.fns[root as usize].name.as_str();
    let mut g = Gen { prog, hir, comp: Some(comp), fns: vec![root], kstate: Vec::new(), kwords: Vec::new(), kmems: Vec::new(), tuples: Vec::new(), bundles: BTreeMap::new(), scopes: Vec::new(), temps: 0, unit: String::new() };
    let f = &model.fns[root as usize];
    let scalar = |g: &Gen, t: &Ty| g.shape(t).is_some();
    if f.params.len() != 2 || !f.params.iter().all(|p| matches!(f.locals[*p as usize].ty, Ty::UInt(n) if n <= 32)) || !scalar(&g, &f.ret) {
        return Err(GenError::new(format!("`{name}`: a kernel takes an element's row and its place in the row (two unsigned integers) and returns one word")));
    }
    // The fns reached (the list grows as they are written), then the units they call.
    let mut fns = String::new();
    let mut k = 0;
    while k < g.fns.len() {
        let i = g.fns[k];
        fns.push_str(&g.model_fn(i)?);
        k += 1;
    }
    let mut units: Vec<usize> = Vec::new();
    let mut seen = HashSet::new();
    fn reach(hir: &hir::Hir, b: &Block, seen: &mut HashSet<usize>, order: &mut Vec<usize>) {
        let mut calls = Vec::new();
        hir::visit_block(b, &mut |_| {}, &mut |x| {
            if let H::Call(c, _) = &x.kind {
                calls.push(c.0 as usize);
            }
        });
        for c in calls {
            if seen.insert(c) {
                reach(hir, &hir.units[c].body, seen, order);
                order.push(c);
            }
        }
    }
    for i in g.fns.clone() {
        reach(hir, &model.fns[i as usize].body, &mut seen, &mut units);
    }
    let mut ufns = String::new();
    for u in units {
        ufns.push_str(&g.unit(u)?);
    }
    let mut out = format!("// Generated by `machine shader --kernel {name}` (SPEC 12.4). Not to be edited.\n");
    out.push_str(PRELUDE);
    for (ty, tn) in g.tuples.clone() {
        let Ty::Tuple(items) = &ty else { unreachable!() };
        let mut s = format!("struct {tn} {{\n");
        for (k, (_, t)) in items.iter().enumerate() {
            let _ = writeln!(s, "    f{k}: {},", g.wty(t)?);
        }
        s.push_str("}\n");
        out.push_str(&s);
    }
    for s in g.bundles.values() {
        out.push_str(s);
    }
    // (`st`: the grid's width and height, then the state's words.)
    out.push_str("@group(0) @binding(0) var<storage, read> st: array<u32>;\n@group(0) @binding(1) var<storage, read_write> outp: array<u32>;\n");
    let mut mems = Vec::new();
    for (k, mi) in g.kmems.iter().enumerate() {
        let m = &model.mems[*mi as usize];
        let _ = writeln!(out, "@group(0) @binding({}) var<storage, read> mem_{}: array<u32>;", 2 + k, wident(&m.name));
        mems.push(m.name.clone());
    }
    out.push_str(&ufns);
    out.push_str(&fns);
    let ret = match g.shape(&f.ret) {
        Some(_) if matches!(f.ret, Ty::Bool) => "u32(v)",
        Some((_, true)) => "bitcast<u32>(v)",
        _ => "v",
    };
    // (The element by a name a host need not know the kernel's for.)
    let _ = writeln!(out, "fn kernel_at(row: u32, x: u32) -> u32 {{\n    let v = fn_{}(row, x);\n    return {ret};\n}}", wident(fname));
    let _ = writeln!(out, "@compute @workgroup_size(8, 8)\nfn kernel(@builtin(global_invocation_id) g: vec3<u32>) {{\n    if (g.x >= st[0] || g.y >= st[1]) {{ return; }}\n    let v = fn_{}(g.y, g.x);\n    outp[g.y * st[0] + g.x] = {ret};\n}}", wident(fname));
    let versions = g.kmems.iter().map(|mi| model.memo.as_ref().and_then(|m| m.mems.iter().position(|x| x == mi))).collect();
    let state_versioned = model.memo.as_ref().is_some_and(|m| g.kstate.iter().all(|(i, _)| m.states.contains(i)));
    Ok(Kernel { wgsl: out, component: comp.name.clone(), function: fname.to_string(), state: g.kwords.clone(), mems, versions, state_versioned })
}

/// Rust for a host of the crate `crate_name` that holds the component:
/// the words of state the kernel reads and its memories, from the
/// component as it stands.
pub fn kernel_inputs(k: &Kernel, crate_name: &str) -> String {
    let c = ident(&k.component);
    let mut s = format!("// Generated by `machine shader --kernel {}.{}`: what the kernel reads, from the component.\n/// The state's words, in the order the shader has them (after the grid's width and height).\npub fn kernel_state(dev: &{crate_name}::{c}) -> Vec<u32> {{\n    vec![\n", k.component, k.function);
    for w in &k.state {
        let x = format!("dev{}", w.rust_path);
        let _ = writeln!(s, "        {},", if w.signed { format!("({x} as i32) as u32") } else { format!("{x} as u32") });
    }
    let _ = write!(s, "    ]\n}}\n/// The memories, in the order of the shader's bindings (from 2).\npub fn kernel_mems(dev: &{crate_name}::{c}) -> Vec<(&'static str, Vec<u32>)> {{\n    vec![\n");
    for m in &k.mems {
        let _ = writeln!(s, "        ({m:?}, dev.{}.iter().map(|v| *v as u32).collect()),", ident(m));
    }
    s.push_str("    ]\n}\n");
    // The log of a host that makes the kernel later (SPEC 12.4): only
    // where every memory the kernel reads is versioned.
    if k.versions.iter().all(|v| v.is_some()) {
        let _ = write!(s, r#"
/// A kernel's invocations kept for a host that makes them later, each
/// with what it read: before an invocation, every block of a memory the
/// kernel reads that was written since it last went into the log, as it
/// now stands. Words: `0, n, each of the n memories' length` when the log
/// starts (or starts over); `1, memory, first cell, cells, the cells` for a
/// block; `3, n, the state's n words, m, the m arguments` for an
/// invocation; `4, m, the m arguments` for one whose state is the last
/// one's. The host makes them in order.
#[derive(Default)]
pub struct KernelLog {{
    pub words: Vec<u32>,
    seen: Vec<Vec<u64>>,
    all: Vec<u64>,
    /// The component's count of versions when it was last looked over,
    /// and the state then.
    epoch: Option<u64>,
    state: Vec<u32>,
}}
impl KernelLog {{
    /// Every block is to go into the log again (the host's copy is gone).
    pub fn forget(&mut self) {{
        self.seen.clear();
        self.all.clear();
        self.epoch = None;
        self.state.clear();
    }}
    /// The model invoked the kernel with `args`.
    pub fn invoke(&mut self, dev: &{crate_name}::{c}, args: &[u32]) {{
        if self.seen.is_empty() {{
            self.words.extend([0, {n}{sizes}]);
        }}
        self.seen.resize({n}, Vec::new());
        self.all.resize({n}, u64::MAX);
        // (Nothing versioned was written since the last invocation: the
        // same memory, the same state.)
        if {versioned} && self.epoch == Some(dev.memo_epoch) {{
            self.words.extend([4, args.len() as u32]);
            self.words.extend(args);
            return;
        }}
        self.epoch = Some(dev.memo_epoch);
"#, n = k.mems.len(), versioned = k.state_versioned, sizes = k.mems.iter().map(|m| format!(", dev.{}.len() as u32", ident(m))).collect::<String>());
        for (i, (m, v)) in k.mems.iter().zip(&k.versions).enumerate() {
            let v = v.unwrap();
            let m = ident(m);
            let _ = write!(s, r#"        {{
            let (versions, cells) = (&dev.memo_blocks[{v}], &dev.{m});
            let seen = &mut self.seen[{i}];
            if seen.len() != versions.len() || self.all[{i}] != dev.memo_all[{v}] {{
                *seen = vec![u64::MAX; versions.len()];
                self.all[{i}] = dev.memo_all[{v}];
            }}
            for b in 0..versions.len() {{
                if seen[b] != versions[b] {{
                    seen[b] = versions[b];
                    let at = b * 64;
                    let n = (cells.len() - at).min(64);
                    self.words.extend([1, {i}, at as u32, n as u32]);
                    self.words.extend(cells[at..at + n].iter().map(|v| *v as u32));
                }}
            }}
        }}
"#);
        }
        s.push_str("        let state = kernel_state(dev);
        if state == self.state {
            self.words.extend([4, args.len() as u32]);
        } else {
            self.words.extend([3, state.len() as u32]);
            self.words.extend(&state);
            self.words.push(args.len() as u32);
            self.state = state;
        }
        self.words.extend(args);
    }
}
");
    }
    s
}

/// `text` with each `#n;` made the n-th word.
fn fill(text: &str, word: &dyn Fn(usize) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('#') {
        out.push_str(&rest[..i]);
        let end = rest[i..].find(';').map_or(rest.len(), |e| i + e);
        out.push_str(&word(rest[i + 1..end].parse().unwrap_or(0)));
        rest = &rest[(end + 1).min(rest.len())..];
    }
    out.push_str(rest);
    out
}

/// A name WGSL takes (its reserved words are not the description's).
fn wident(name: &str) -> String {
    const RESERVED: &[&str] = &["type", "final", "default", "struct", "var", "let", "fn", "loop", "switch", "case", "continue", "break", "return", "if", "else", "for", "while", "true", "false", "const", "override", "alias", "discard", "enable", "diagnostic", "requires", "continuing", "const_assert", "ref", "ptr", "array", "vec2", "vec3", "vec4", "mat2x2", "sampler", "texture", "atomic", "bool", "f32", "f16", "i32", "u32", "self", "super", "target", "mod", "out", "in", "inout", "filter", "mask", "sample", "precision", "attribute", "new", "do", "enum", "impl", "use", "where", "macro", "match", "move", "priv", "pub", "static", "extern", "unsafe", "async", "await", "become", "catch", "class", "export", "import", "module", "namespace", "private", "protected", "public", "typedef", "union", "using", "virtual", "volatile", "this", "null", "void", "goto", "inline", "interface", "invariant", "layout", "noinline", "nointerpolation", "partition", "pass", "patch", "premerge", "regardless", "register", "requires", "resource", "restrict", "snorm", "subroutine", "technique", "throw", "try", "unless", "unorm", "varying", "wgsl", "with", "writeonly", "yield", "active", "alignas", "alignof", "as", "asm", "asm_fragment", "auto", "binding_array", "cast", "centroid", "column_major", "common", "compile", "compile_fragment", "concept", "const_cast", "consteval", "constexpr", "constinit", "crate", "debugger", "decltype", "delete", "demote", "demote_to_helper", "dynamic_cast", "explicit", "fallthrough", "friend", "from", "fxgroup", "get", "handle", "highp", "lowp", "mediump", "meta", "mutable", "noexcept", "nopersp", "nullptr", "of", "operator", "package", "packoffset", "pixelfragment", "quat", "readonly", "reinterpret_cast", "row_major", "set", "shared", "sizeof", "smooth", "static_assert", "static_cast", "std", "template", "thread_local", "typeid", "typeof", "typename", "linear", "flat", "perspective"];
    if RESERVED.contains(&name) || name.starts_with("__") {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

fn kind_name(k: &H) -> &'static str {
    match k {
        H::Str(_) => "a string",
        H::Register(_) | H::RegField(..) | H::RegView(..) | H::Mode(_) | H::Latch(_) => "a register (a unit touches none)",
        H::SpaceRead(..) | H::SpaceWrite(..) | H::SpaceCell(..) => "memory (a unit touches none)",
        H::State(..) | H::ModelMem(..) | H::Port(..) | H::BusCall(..) => "a component's state (a unit touches none)",
        _ => "an expression of this kind",
    }
}

fn stmt_name(k: &S) -> &'static str {
    match k {
        S::Raise(..) => "a fault raised",
        S::SpaceWrite(..) | S::OperandWrite(..) => "a write",
        _ => "a statement of this kind",
    }
}
