//! Derived state (SPEC 8.3c): a model's `derived` state and memories,
//! kept by the compiler rather than by hand.
//!
//! `derived name: T = expr;` is a state whose value is always `expr` over
//! the model's other state and memories; `derived mem name: [T; N] [i] =
//! expr;` a memory whose element `i` is always `expr`, reading memories at
//! `i` (or at `a * i + b`) and constant derived memories anywhere. They are
//! what an emulator keeps beside the hardware's own state (a register's
//! value expanded, the planes in another layout, a table): the hardware's
//! description holds only the state itself, and the declarations say how
//! the rest follows from it.
//!
//! The rewrite is of the checked model, before its analyses and the
//! backends: after every assignment to something a derived value reads, the
//! value is worked out again (a derived memory's elements at the written
//! index alone); assigning a derived value is an error. The generator
//! initialises them (a derived memory whole, then the states in their
//! order), so they hold from the start.

use std::collections::HashMap;

use machine_syntax::ast::BinaryOp;
use machine_syntax::span::Span;

use crate::hir::*;
use crate::ty::Ty;

/// A derived memory's reads of a memory: at `a * i + b`.
#[derive(Clone, Copy)]
struct Affine {
    dm: u32,
    a: i128,
    b: i128,
}

struct Plan<'a> {
    /// The component (the states' and memories' owner).
    comp: crate::program::DefId,
    states: &'a [ModelState],
    mems: &'a [ModelMem],
    init_locals: &'a [Local],
    /// Per state, the derived states to work out again when it is written
    /// (in declaration order).
    after_state: Vec<Vec<u32>>,
    /// Per memory, the derived states to work out again, and the derived
    /// memories' elements.
    after_mem: Vec<(Vec<u32>, Vec<Affine>)>,
}

/// The cells an expression reads: states and memories.
fn reads(e: &Expr, states: &mut Vec<u32>, mems: &mut Vec<u32>) {
    visit_expr(e, &mut |_| {}, &mut |x| match &x.kind {
        ExprKind::State(_, i) => states.push(*i),
        ExprKind::ModelMem(_, m) => mems.push(*m),
        _ => {}
    });
}

/// `k` as `a * i + b` over local `i`.
fn affine(k: &Expr, i: LocalId) -> Option<(i128, i128)> {
    let strip = |e: &Expr| -> Expr {
        let mut e = e;
        while let ExprKind::Cast(x) = &e.kind {
            e = x;
        }
        e.clone()
    };
    let k = strip(k);
    match &k.kind {
        ExprKind::Local(l) if *l == i => Some((1, 0)),
        ExprKind::Binary(BinaryOp::Mul, x, y) => match (&strip(x).kind, &strip(y).kind) {
            (ExprKind::Local(l), ExprKind::Int(a)) | (ExprKind::Int(a), ExprKind::Local(l)) if *l == i && *a > 0 => Some((*a, 0)),
            _ => None,
        },
        ExprKind::Binary(BinaryOp::Add, x, y) => match (affine(x, i), &strip(y).kind, affine(y, i), &strip(x).kind) {
            (Some((a, b)), ExprKind::Int(c), _, _) => Some((a, b + c)),
            (_, _, Some((a, b)), ExprKind::Int(c)) => Some((a, b + c)),
            _ => None,
        },
        _ => None,
    }
}

pub fn apply(comp: crate::program::DefId, states: &[ModelState], mems: &[ModelMem], handlers: &mut [Handler], fns: &mut [ModelFn], init_locals: &[Local]) -> Result<(), String> {
    if !states.iter().any(|s| s.derived) && !mems.iter().any(|m| m.derived.is_some()) {
        return Ok(());
    }
    // Derived states: what each reads, through the derived states it reads.
    let mut inputs: Vec<(Vec<u32>, Vec<u32>)> = Vec::new();
    for (i, s) in states.iter().enumerate() {
        let (mut st, mut me) = (Vec::new(), Vec::new());
        if s.derived {
            let e = s.init.as_ref().ok_or_else(|| format!("derived `{}` has no value", s.name))?;
            reads(e, &mut st, &mut me);
            if let Some(j) = st.iter().find(|&&j| j as usize >= i) {
                return Err(format!("derived `{}` reads `{}`, declared after it (or itself)", s.name, states[*j as usize].name));
            }
            if let Some(m) = me.iter().find(|&&m| mems[m as usize].derived.is_some()) {
                return Err(format!("derived `{}` reads the derived memory `{}`", s.name, mems[*m as usize].name));
            }
            // (Through the derived states it reads, already closed.)
            for j in st.clone() {
                if states[j as usize].derived {
                    let (a, b) = inputs[j as usize].clone();
                    st.extend(a);
                    me.extend(b);
                }
            }
        }
        inputs.push((st, me));
    }
    let mut after_state = vec![Vec::new(); states.len()];
    let mut after_mem: Vec<(Vec<u32>, Vec<Affine>)> = vec![(Vec::new(), Vec::new()); mems.len()];
    for (d, s) in states.iter().enumerate() {
        if !s.derived {
            continue;
        }
        for &j in &inputs[d].0 {
            if !after_state[j as usize].contains(&(d as u32)) {
                after_state[j as usize].push(d as u32);
            }
        }
        for &m in &inputs[d].1 {
            if !after_mem[m as usize].0.contains(&(d as u32)) {
                after_mem[m as usize].0.push(d as u32);
            }
        }
    }
    // Derived memories: their reads at their index.
    for (dm, m) in mems.iter().enumerate() {
        let Some(dv) = &m.derived else { continue };
        let mut bad: Option<String> = None;
        let mut found: Vec<(u32, i128, i128)> = Vec::new();
        visit_expr(&dv.expr, &mut |_| {}, &mut |x| match &x.kind {
            ExprKind::State(_, i) => bad = Some(format!("derived mem `{}` reads the state `{}`", m.name, states[*i as usize].name)),
            ExprKind::Index(b, k) => {
                if let ExprKind::ModelMem(_, src) = &b.kind {
                    let srcm = &mems[*src as usize];
                    match &srcm.derived {
                        // A constant table: read anywhere.
                        Some(sd) => {
                            let (mut st, mut me) = (Vec::new(), Vec::new());
                            reads(&sd.expr, &mut st, &mut me);
                            if !st.is_empty() || !me.is_empty() {
                                bad = Some(format!("derived mem `{}` reads `{}`, derived from other state", m.name, srcm.name));
                            }
                        }
                        None => match affine(k, dv.index) {
                            Some((a, b)) => found.push((*src, a, b)),
                            None => bad = Some(format!("derived mem `{}` reads `{}` at an index other than `a * i + b`", m.name, srcm.name)),
                        },
                    }
                }
            }
            _ => {}
        });
        if let Some(b) = bad {
            return Err(b);
        }
        for (src, a, b) in found {
            if mems[src as usize].direct.is_some() {
                return Err(format!("derived mem `{}` reads `{}`, which the board writes directly", m.name, mems[src as usize].name));
            }
            let v = &mut after_mem[src as usize].1;
            if !v.iter().any(|x| x.dm == dm as u32 && x.a == a && x.b == b) {
                v.push(Affine { dm: dm as u32, a, b });
            }
        }
    }
    let plan = Plan { comp, states, mems, init_locals, after_state, after_mem };
    let mut err = None;
    for h in handlers.iter_mut() {
        let mut rw = Rw { plan: &plan, locals: &mut h.locals, err: &mut err };
        rw.block(&mut h.body);
    }
    for f in fns.iter_mut() {
        let mut rw = Rw { plan: &plan, locals: &mut f.locals, err: &mut err };
        rw.block(&mut f.body);
    }
    match err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct Rw<'a, 'p> {
    plan: &'a Plan<'p>,
    locals: &'a mut Vec<Local>,
    err: &'a mut Option<String>,
}

fn stmt(kind: StmtKind, span: Span) -> Stmt {
    Stmt { kind, span }
}

fn ex(kind: ExprKind, ty: Ty, span: Span) -> Expr {
    Expr { kind, ty, span }
}

/// What a place writes: a state, or a memory (and the index, when the place
/// is the memory's element itself).
enum Root {
    State(u32),
    Mem(u32, Option<Expr>),
}

fn root(p: &Expr) -> Option<Root> {
    match &p.kind {
        ExprKind::State(_, i) => Some(Root::State(*i)),
        ExprKind::Index(b, k) => match &b.kind {
            ExprKind::ModelMem(_, m) => Some(Root::Mem(*m, Some((**k).clone()))),
            _ => match root(b)? {
                Root::State(i) => Some(Root::State(i)),
                Root::Mem(m, _) => Some(Root::Mem(m, None)),
            },
        },
        ExprKind::Field(b, _) | ExprKind::TupleField(b, _) | ExprKind::Slice(b, ..) => match root(b)? {
            Root::State(i) => Some(Root::State(i)),
            Root::Mem(m, _) => Some(Root::Mem(m, None)),
        },
        ExprKind::ModelMem(_, m) => Some(Root::Mem(*m, None)),
        _ => None,
    }
}

impl Rw<'_, '_> {
    /// `e` (of the initialisers' locals) for this body: its locals copied
    /// in, `index` (when given) to `to`.
    fn adopt(&mut self, e: &Expr, index: Option<(LocalId, LocalId)>) -> Expr {
        let mut map: HashMap<LocalId, LocalId> = HashMap::new();
        if let Some((from, to)) = index {
            map.insert(from, to);
        }
        let mut e = e.clone();
        let src = self.plan.init_locals;
        let locals = &mut *self.locals;
        let mut f = |l: LocalId| -> LocalId {
            *map.entry(l).or_insert_with(|| {
                locals.push(src[l as usize].clone());
                (locals.len() - 1) as LocalId
            })
        };
        remap_expr(&mut e, &mut f);
        e
    }

    fn new_local(&mut self, name: &str, ty: Ty, span: Span) -> LocalId {
        self.locals.push(Local { name: name.into(), ty, span, mutable: false });
        (self.locals.len() - 1) as LocalId
    }

    /// `state = its value`
    fn recompute_state(&mut self, d: u32, span: Span) -> Stmt {
        let s = &self.plan.states[d as usize];
        let v = self.adopt(s.init.as_ref().unwrap(), None);
        stmt(StmtKind::Assign(ex(ExprKind::State(self.plan.comp, d), s.ty.clone(), span), v), span)
    }

    /// The statements of `place = value`, the derived values after it.
    fn assign(&mut self, p: Expr, v: Expr, span: Span) -> Vec<Stmt> {
        let Some(r) = root(&p) else { return vec![stmt(StmtKind::Assign(p, v), span)] };
        match r {
            Root::State(i) => {
                if self.plan.states[i as usize].derived {
                    *self.err = Some(format!("`{}` is derived: it is not assigned", self.plan.states[i as usize].name));
                }
                let after = self.plan.after_state[i as usize].clone();
                let mut out = vec![stmt(StmtKind::Assign(p, v), span)];
                for d in after {
                    out.push(self.recompute_state(d, span));
                }
                out
            }
            Root::Mem(m, k) => {
                let mm = &self.plan.mems[m as usize];
                if mm.derived.is_some() {
                    *self.err = Some(format!("`{}` is derived: it is not assigned", mm.name));
                }
                let (dstates, dmems) = self.plan.after_mem[m as usize].clone();
                if dstates.is_empty() && dmems.is_empty() {
                    return vec![stmt(StmtKind::Assign(p, v), span)];
                }
                let mut out = Vec::new();
                let mut p = p;
                // The element's index, once (the derived elements at it).
                let at = match k {
                    Some(k) if !dmems.is_empty() => {
                        let kl = self.new_local("derived_at", k.ty.clone(), span);
                        out.push(stmt(StmtKind::Let(LetTarget::Local(kl), Some(k.clone())), span));
                        if let ExprKind::Index(_, kk) = &mut p.kind {
                            **kk = ex(ExprKind::Local(kl), k.ty.clone(), span);
                        }
                        Some((kl, k.ty.clone()))
                    }
                    None if !dmems.is_empty() => {
                        *self.err = Some(format!("`{}` written other than an element at a time: its derived memories cannot follow", mm.name));
                        None
                    }
                    _ => None,
                };
                out.push(stmt(StmtKind::Assign(p, v), span));
                for d in dstates {
                    out.push(self.recompute_state(d, span));
                }
                if let Some((kl, kty)) = at {
                    for af in dmems {
                        out.push(self.recompute_elem(af, kl, &kty, span));
                    }
                }
                out
            }
        }
    }

    /// Derived memory `af.dm`'s element whose `a * i + b` is the local `kl`.
    fn recompute_elem(&mut self, af: Affine, kl: LocalId, kty: &Ty, span: Span) -> Stmt {
        let dmem = &self.plan.mems[af.dm as usize];
        let dv = dmem.derived.as_ref().unwrap();
        let u = Ty::UInt(32);
        let int = |v: i128| ex(ExprKind::Int(v), u.clone(), span);
        let k = ex(ExprKind::Cast(Box::new(ex(ExprKind::Local(kl), kty.clone(), span))), u.clone(), span);
        let bin = |op: BinaryOp, a: Expr, b: Expr, t: Ty| ex(ExprKind::Binary(op, Box::new(a), Box::new(b)), t, span);
        // i = (k - b) / a, where k >= b, (k - b) % a == 0 and i < len.
        let rel = if af.b == 0 { k.clone() } else { bin(BinaryOp::Sub, k.clone(), int(af.b), u.clone()) };
        let i_expr = if af.a == 1 { rel.clone() } else { bin(BinaryOp::Div, rel.clone(), int(af.a), u.clone()) };
        let il = self.new_local("derived_i", u.clone(), span);
        let value = self.adopt(&dv.expr, Some((dv.index, il)));
        let place = ex(
            ExprKind::Index(Box::new(ex(ExprKind::ModelMem(self.plan.comp, af.dm), Ty::Array(Box::new(dmem.elem.clone()), dmem.len), span)), Box::new(ex(ExprKind::Local(il), u.clone(), span))),
            dmem.elem.clone(),
            span,
        );
        // { let i = ...; if i < len { mem[i] = value; } }, under `k >= b`
        // and `(k - b) % a == 0` where they are not trivially true.
        let within = bin(BinaryOp::Lt, ex(ExprKind::Local(il), u.clone(), span), int(dmem.len as i128), Ty::Bool);
        let checked = Block {
            stmts: vec![
                stmt(StmtKind::Let(LetTarget::Local(il), Some(i_expr)), span),
                stmt(StmtKind::If(within, Block { stmts: vec![stmt(StmtKind::Assign(place, value), span)], span }, None), span),
            ],
            span,
        };
        let mut pre = Vec::new();
        if af.b != 0 {
            pre.push(bin(BinaryOp::Ge, k.clone(), int(af.b), Ty::Bool));
        }
        if af.a != 1 {
            pre.push(bin(BinaryOp::Eq, bin(BinaryOp::Rem, rel, int(af.a), u.clone()), int(0), Ty::Bool));
        }
        match pre.into_iter().reduce(|a, b| bin(BinaryOp::And, a, b, Ty::Bool)) {
            None => stmt(StmtKind::Expr(ex(ExprKind::Block(checked), Ty::Unit, span)), span),
            Some(c) => stmt(StmtKind::If(c, checked, None), span),
        }
    }

    fn block(&mut self, b: &mut Block) {
        let stmts = std::mem::take(&mut b.stmts);
        for s in stmts {
            self.stmt_into(s, &mut b.stmts);
        }
    }

    fn stmt_into(&mut self, mut s: Stmt, out: &mut Vec<Stmt>) {
        match s.kind {
            StmtKind::Assign(p, mut v) => {
                let mut p = p;
                self.expr(&mut p);
                self.expr(&mut v);
                out.extend(self.assign(p, v, s.span));
            }
            _ => {
                self.stmt(&mut s);
                out.push(s);
            }
        }
    }

    fn one_stmt(&mut self, s: &mut Stmt) {
        let span = s.span;
        let taken = std::mem::replace(s, stmt(StmtKind::Error, span));
        let mut out = Vec::new();
        self.stmt_into(taken, &mut out);
        *s = if out.len() == 1 { out.pop().unwrap() } else { stmt(StmtKind::Expr(ex(ExprKind::Block(Block { stmts: out, span }), Ty::Unit, span)), span) };
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let(_, Some(v)) | StmtKind::Expr(v) | StmtKind::OperandWrite(_, v) | StmtKind::Assert(v, _) | StmtKind::Return(Some(v)) => self.expr(v),
            StmtKind::If(c, t, el) => {
                self.expr(c);
                self.block(t);
                if let Some(el) = el {
                    self.one_stmt(el);
                }
            }
            StmtKind::Match(x, arms) => {
                self.expr(x);
                for a in arms {
                    self.arm(a);
                }
            }
            StmtKind::For(_, _, _, b) | StmtKind::Loop(b) => self.block(b),
            StmtKind::While(c, b) => {
                self.expr(c);
                self.block(b);
            }
            StmtKind::Expect(xs) | StmtKind::Raise(_, xs) | StmtKind::RunInstruction(_, xs) => xs.iter_mut().for_each(|x| self.expr(x)),
            StmtKind::SpaceWrite(_, _, a, b) => {
                self.expr(a);
                self.expr(b);
            }
            StmtKind::Emit { args, value, .. } => {
                args.iter_mut().for_each(|x| self.expr(x));
                self.expr(value);
            }
            _ => {}
        }
    }

    fn arm(&mut self, a: &mut Arm) {
        match &mut a.body {
            ArmBody::Expr(x) => self.expr(x),
            ArmBody::Block(b) => self.block(b),
        }
    }

    /// Statements inside expressions (blocks, ifs, matches).
    fn expr(&mut self, x: &mut Expr) {
        match &mut x.kind {
            ExprKind::Block(b) => self.block(b),
            ExprKind::If(c, t, el) => {
                self.expr(c);
                self.block(t);
                if let Some(el) = el {
                    self.expr(el);
                }
            }
            ExprKind::Match(s, arms) => {
                self.expr(s);
                for a in arms {
                    self.arm(a);
                }
            }
            ExprKind::Unary(_, a) | ExprKind::Cast(a) | ExprKind::Field(a, _) | ExprKind::TupleField(a, _) | ExprKind::Slice(a, ..) | ExprKind::ArrayRepeat(a, _) | ExprKind::PortClocks(_, a) => self.expr(a),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Ternary(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            ExprKind::Call(_, xs) | ExprKind::Builtin(_, xs) | ExprKind::BundleLit(_, xs) | ExprKind::Tuple(xs) | ExprKind::Array(xs) | ExprKind::BusCall(_, _, xs) | ExprKind::SignalLevel(_, _, xs) | ExprKind::ModelFnCall(_, xs) => {
                xs.iter_mut().for_each(|c| self.expr(c))
            }
            _ => {}
        }
    }
}

fn remap_block(b: &mut Block, f: &mut dyn FnMut(LocalId) -> LocalId) {
    for s in &mut b.stmts {
        remap_stmt(s, f);
    }
}

fn remap_target(t: &mut LetTarget, f: &mut dyn FnMut(LocalId) -> LocalId) {
    match t {
        LetTarget::Local(l) => *l = f(*l),
        LetTarget::Tuple(ts) => ts.iter_mut().for_each(|t| remap_target(t, f)),
        LetTarget::Discard => {}
    }
}

fn remap_stmt(s: &mut Stmt, f: &mut dyn FnMut(LocalId) -> LocalId) {
    match &mut s.kind {
        StmtKind::Let(t, v) => {
            if let Some(v) = v {
                remap_expr(v, f);
            }
            remap_target(t, f);
        }
        StmtKind::Expr(x) | StmtKind::OperandWrite(_, x) | StmtKind::Assert(x, _) | StmtKind::Return(Some(x)) => remap_expr(x, f),
        StmtKind::If(c, t, el) => {
            remap_expr(c, f);
            remap_block(t, f);
            if let Some(el) = el {
                remap_stmt(el, f);
            }
        }
        StmtKind::Match(x, arms) => {
            remap_expr(x, f);
            for a in arms {
                match &mut a.body {
                    ArmBody::Expr(e) => remap_expr(e, f),
                    ArmBody::Block(b) => remap_block(b, f),
                }
            }
        }
        StmtKind::For(l, _, _, b) => {
            *l = f(*l);
            remap_block(b, f);
        }
        StmtKind::Loop(b) => remap_block(b, f),
        StmtKind::While(c, b) => {
            remap_expr(c, f);
            remap_block(b, f);
        }
        StmtKind::Assign(a, b) | StmtKind::SpaceWrite(_, _, a, b) => {
            remap_expr(a, f);
            remap_expr(b, f);
        }
        StmtKind::Expect(xs) | StmtKind::Raise(_, xs) | StmtKind::RunInstruction(_, xs) => xs.iter_mut().for_each(|x| remap_expr(x, f)),
        _ => {}
    }
}

pub(crate) fn remap_expr(x: &mut Expr, f: &mut dyn FnMut(LocalId) -> LocalId) {
    match &mut x.kind {
        ExprKind::Local(l) => *l = f(*l),
        ExprKind::Block(b) => remap_block(b, f),
        ExprKind::If(c, t, el) => {
            remap_expr(c, f);
            remap_block(t, f);
            if let Some(el) = el {
                remap_expr(el, f);
            }
        }
        ExprKind::Match(s, arms) => {
            remap_expr(s, f);
            for a in arms {
                match &mut a.body {
                    ArmBody::Expr(e) => remap_expr(e, f),
                    ArmBody::Block(b) => remap_block(b, f),
                }
            }
        }
        ExprKind::Unary(_, a) | ExprKind::Cast(a) | ExprKind::Field(a, _) | ExprKind::TupleField(a, _) | ExprKind::Slice(a, ..) | ExprKind::ArrayRepeat(a, _) | ExprKind::PortClocks(_, a) | ExprKind::OperandField(a, _) | ExprKind::OperandTail(a) | ExprKind::TailOperand(a, _) | ExprKind::SpaceRead(_, _, a) | ExprKind::SpaceCell(_, a) => remap_expr(a, f),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::SpaceWrite(_, _, a, b) => {
            remap_expr(a, f);
            remap_expr(b, f);
        }
        ExprKind::Ternary(a, b, c) => {
            remap_expr(a, f);
            remap_expr(b, f);
            remap_expr(c, f);
        }
        ExprKind::Call(_, xs) | ExprKind::Builtin(_, xs) | ExprKind::BundleLit(_, xs) | ExprKind::Tuple(xs) | ExprKind::Array(xs) | ExprKind::KindSelect(_, xs) | ExprKind::FnCall(_, xs) | ExprKind::BusCall(_, _, xs) | ExprKind::SignalLevel(_, _, xs) | ExprKind::ModelFnCall(_, xs) => {
            xs.iter_mut().for_each(|c| remap_expr(c, f))
        }
        _ => {}
    }
}
