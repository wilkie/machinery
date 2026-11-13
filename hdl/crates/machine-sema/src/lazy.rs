//! Lazy views (SPEC 11.0a): a register view written from a unit's result is
//! kept as the unit's arguments and worked out when read.
//!
//! For a `lazy view` of register `R`, every write `R.view = U(args)` (a
//! unit returning the view's bundle) stores the arguments in hidden
//! registers, the slots, with a tag naming `U` and a mask of the bits of `R`
//! the record now holds. Reads of those bits work them out from the record:
//! a field of the view computes only that field (`U(slots).f`), a wider read
//! puts the record's bits into `R`'s value. Any other write of the bits
//! takes them back from the record (clears them in the mask). The
//! architectural value is the same at every read; what changes is that a
//! value written and written again before anything reads it is never
//! worked out.
//!
//! The rewrite is of the HIR, before the backends: the interpreter, the
//! tracing profiles and the compiled code see ordinary registers. In
//! compiled code the tag and the mask are usually known, so a condition
//! after an ALU operation becomes the one flag it reads.

use std::collections::BTreeSet;

use machine_syntax::ast::{BinaryOp, UnaryOp};
use machine_syntax::span::Span;

use crate::hir::*;
use crate::program::DefId;
use crate::ty::Ty;

/// What a lazy view of one register keeps.
struct Lazy {
    reg: DefId,
    reg_name: String,
    /// `R`'s width.
    w: u32,
    /// The lazy view's bundle, and per bundle field its register field.
    bundle: DefId,
    mapping: Vec<u32>,
    /// `R`'s fields: offset, width, type.
    fields: Vec<(u32, u32, Ty)>,
    /// The units a write may be kept as; a write of the `i`th has tag `i + 1`.
    units: Vec<UnitInstId>,
    /// Per unit, its parameters' types.
    params: Vec<Vec<Ty>>,
    /// The slots (one per argument position) and their types.
    slots: Vec<(DefId, Ty)>,
    tag: DefId,
    mask: DefId,
    /// The view's bits of `R`.
    vbits: u128,
}

fn bits(off: u32, width: u32) -> u128 {
    let m = if width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
    m << off
}

fn int_width(t: &Ty, hir: &Hir) -> Option<u32> {
    match t {
        Ty::UInt(w) => Some(*w),
        Ty::Bool => Some(1),
        Ty::Enum(d) => hir.enums.iter().find(|e| e.def == *d).map(|e| e.width),
        _ => None,
    }
}

fn round(w: u32) -> u32 {
    match w {
        0..=8 => 8,
        9..=16 => 16,
        17..=32 => 32,
        33..=64 => 64,
        _ => 128,
    }
}

/// Apply every lazy view of every isa. Hidden registers take DefIds from
/// `next` up (they name no item of the program).
pub fn apply(hir: &mut Hir, next: &mut u32) -> Result<(), String> {
    for i in 0..hir.isas.len() {
        let views: Vec<(DefId, u32)> = hir.isas[i]
            .registers
            .iter()
            .flat_map(|r| r.views.iter().enumerate().filter(|(_, v)| v.lazy).map(move |(j, _)| (r.def, j as u32)))
            .collect();
        for (reg, view) in views {
            apply_one(hir, i, reg, view, next)?;
        }
    }
    Ok(())
}

fn apply_one(hir: &mut Hir, isa: usize, reg: DefId, view: u32, next: &mut u32) -> Result<(), String> {
    let r = hir.isas[isa].registers.iter().find(|r| r.def == reg).unwrap().clone();
    let v = &r.views[view as usize];
    let Ty::UInt(w) = r.ty else { return Err(format!("lazy view `{}.{}`: the register is not an unsigned integer", r.name, v.name)) };
    let Ty::Bundle(bundle) = v.ty else { unreachable!() };
    let fields: Vec<(u32, u32, Ty)> = r.fields.iter().map(|f| (f.offset, int_width(&f.ty, hir).unwrap_or(w), f.ty.clone())).collect();
    let vbits = v.mapping.iter().fold(0u128, |m, &f| m | bits(fields[f as usize].0, fields[f as usize].1));
    // The units written to the view.
    let mut units = BTreeSet::new();
    {
        let mut find = |b: &Block| {
            visit_block(
                b,
                &mut |s| {
                    if let StmtKind::Assign(p, x) = &s.kind {
                        if let (ExprKind::RegView(d, j), ExprKind::Call(u, _)) = (&p.kind, &x.kind) {
                            if *d == reg && *j == view {
                                units.insert(*u);
                            }
                        }
                    }
                },
                &mut |_| {},
            )
        };
        for f in &hir.isas[isa].fns {
            find(&f.body);
        }
        for ins in &hir.isas[isa].instructions {
            if let Some(b) = &ins.semantics {
                find(b);
            }
        }
    }
    let units: Vec<UnitInstId> = units.into_iter().collect();
    if units.is_empty() {
        return Err(format!("lazy view `{}.{}`: nothing writes it from a unit", r.name, v.name));
    }
    let params: Vec<Vec<Ty>> = units
        .iter()
        .map(|u| {
            let ui = &hir.units[u.0 as usize];
            ui.params.iter().map(|p| ui.locals[*p as usize].ty.clone()).collect()
        })
        .collect();
    let n = params.iter().map(|p| p.len()).max().unwrap_or(0);
    let mut hidden = Vec::new();
    let mut fresh = |name: String, ty: Ty, hidden: &mut Vec<Register>| {
        let def = DefId(*next);
        *next += 1;
        hidden.push(Register { def, name, ty, fields: Vec::new(), views: Vec::new() });
        def
    };
    let mut slots = Vec::new();
    for k in 0..n {
        let mut sw = 1;
        for p in &params {
            if let Some(t) = p.get(k) {
                let Some(pw) = int_width(t, hir) else {
                    return Err(format!("lazy view `{}.{}`: a unit's parameter is not a number, a bool or an enum", r.name, v.name));
                };
                sw = sw.max(pw);
            }
        }
        let ty = Ty::UInt(round(sw));
        slots.push((fresh(format!("{}_lazy{k}", r.name), ty.clone(), &mut hidden), ty));
    }
    let tag = fresh(format!("{}_lazy_tag", r.name), Ty::UInt(8), &mut hidden);
    let mask = fresh(format!("{}_lazy_mask", r.name), Ty::UInt(w), &mut hidden);
    hir.isas[isa].lazy_records.extend(hidden.iter().map(|r| r.def));
    hir.isas[isa].registers.extend(hidden);
    let lz = Lazy {
        reg,
        reg_name: format!("{}.{}", r.name, v.name),
        w,
        bundle,
        mapping: v.mapping.clone(),
        fields,
        units,
        params,
        slots,
        tag,
        mask,
        vbits,
    };
    let views: Vec<Vec<u32>> = r.views.iter().map(|v| v.mapping.clone()).collect();
    let mut rw = Rw { lz: &lz, views: &views, view, err: None };
    let i = &mut hir.isas[isa];
    for f in &mut i.fns {
        rw.block(&mut f.body, &mut f.locals);
    }
    for k in &mut i.kinds {
        for rule in &mut k.rules {
            match &mut rule.body {
                ArmBody::Expr(x) => rw.expr(x, &mut rule.locals),
                ArmBody::Block(b) => rw.block(b, &mut rule.locals),
            }
        }
    }
    for ins in &mut i.instructions {
        if let Some(b) = &mut ins.semantics {
            rw.block(b, &mut ins.locals);
        }
        if let Some(x) = &mut ins.timing {
            rw.expr(x, &mut ins.timing_locals);
        }
        if let Some(x) = &mut ins.schedule {
            rw.expr(x, &mut ins.schedule_locals);
        }
        if let Some(x) = &mut ins.when {
            rw.expr(x, &mut ins.when_locals);
        }
        if let Some(x) = &mut ins.lock {
            rw.expr(x, &mut ins.lock_locals);
        }
        if let Some(x) = &mut ins.requires {
            rw.expr(x, &mut ins.locals);
        }
        if let Some(rp) = &mut ins.repeat {
            for x in [&mut rp.when, &mut rp.skip, &mut rp.next] {
                rw.expr(x, &mut rp.locals);
            }
            if let Some(x) = &mut rp.cond {
                rw.expr(x, &mut rp.locals);
            }
        }
        if let Some(t) = &mut ins.fault_schedule {
            rw.expr(&mut t.expr, &mut t.locals);
        }
        if let Some(Mnemonic::Expr { locals, expr }) = &mut ins.mnemonic {
            rw.expr(expr, locals);
        }
        for f in ins.flags.modifies.iter_mut().chain(ins.flags.undefined.iter_mut()).chain(ins.flags.reads.iter_mut()) {
            if let Some(x) = &mut f.cond {
                rw.expr(x, &mut ins.flags.locals);
            }
        }
    }
    for l in &mut i.latches {
        rw.expr(&mut l.init, &mut Vec::new());
    }
    for t in [&mut i.fault_cycles, &mut i.interrupt_cycles, &mut i.split_cycles, &mut i.interrupt_schedule, &mut i.fault_schedule].into_iter().flatten() {
        rw.expr(&mut t.expr, &mut t.locals);
    }
    let isa_def = i.def;
    for vs in hir.vectors.iter_mut().filter(|v| v.isa == isa_def) {
        for vr in &mut vs.regs {
            rw.expr(&mut vr.read, &mut vr.locals);
            rw.block(&mut vr.load, &mut vr.locals);
        }
    }
    for t in hir.tests.iter_mut().filter(|t| t.isa == Some(isa_def)) {
        rw.block(&mut t.body, &mut t.locals);
    }
    match rw.err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

struct Rw<'a> {
    lz: &'a Lazy,
    /// Every view of the register: per bundle field, its register field.
    views: &'a [Vec<u32>],
    view: u32,
    err: Option<String>,
}

fn ex(kind: ExprKind, ty: Ty, span: Span) -> Expr {
    Expr { kind, ty, span }
}

fn int(v: u128, ty: &Ty, span: Span) -> Expr {
    ex(ExprKind::Int(v as i128), ty.clone(), span)
}

fn bin(op: BinaryOp, a: Expr, b: Expr, ty: Ty) -> Expr {
    let span = a.span;
    ex(ExprKind::Binary(op, Box::new(a), Box::new(b)), ty, span)
}

fn cast(x: Expr, ty: &Ty) -> Expr {
    if x.ty == *ty {
        return x;
    }
    let span = x.span;
    ex(ExprKind::Cast(Box::new(x)), ty.clone(), span)
}

fn stmt(kind: StmtKind, span: Span) -> Stmt {
    Stmt { kind, span }
}

impl Rw<'_> {
    fn rty(&self) -> Ty {
        Ty::UInt(self.lz.w)
    }

    fn reg(&self, d: DefId, ty: &Ty, span: Span) -> Expr {
        ex(ExprKind::Register(d), ty.clone(), span)
    }

    fn mask(&self, span: Span) -> Expr {
        self.reg(self.lz.mask, &self.rty(), span)
    }

    fn tag(&self, span: Span) -> Expr {
        self.reg(self.lz.tag, &Ty::UInt(8), span)
    }

    /// Unit `t`'s call on the slots.
    fn call(&self, t: usize, span: Span) -> Expr {
        let args = self.lz.params[t]
            .iter()
            .enumerate()
            .map(|(k, pt)| {
                let (d, st) = &self.lz.slots[k];
                cast(self.reg(*d, st, span), pt)
            })
            .collect();
        ex(ExprKind::Call(self.lz.units[t], args), Ty::Bundle(self.lz.bundle), span)
    }

    /// `(mask & b) != 0`
    fn holds(&self, b: u128, span: Span) -> Expr {
        let rty = self.rty();
        bin(BinaryOp::Ne, bin(BinaryOp::BitAnd, self.mask(span), int(b, &rty, span), rty.clone()), int(0, &rty, span), Ty::Bool)
    }

    /// Register field `f` as stored (not worked out).
    fn stored_field(&self, f: u32, span: Span) -> Expr {
        ex(ExprKind::RegField(self.lz.reg, f), self.lz.fields[f as usize].2.clone(), span)
    }

    /// The lazy view's field `j`, read.
    fn view_field(&self, j: usize, span: Span) -> Expr {
        let f = self.lz.mapping[j];
        let (off, width, fty) = self.lz.fields[f as usize].clone();
        let mut arms: Vec<Arm> = (0..self.lz.units.len())
            .map(|t| Arm {
                patterns: vec![Pat::Value(t as i128 + 1)],
                body: ArmBody::Expr(cast(ex(ExprKind::Field(Box::new(self.call(t, span)), j as u32), fty.clone(), span), &fty)),
                span,
            })
            .collect();
        arms.push(Arm { patterns: vec![Pat::Wildcard], body: ArmBody::Expr(self.stored_field(f, span)), span });
        let m = ex(ExprKind::Match(Box::new(self.tag(span)), arms), fty.clone(), span);
        let then = Block { stmts: vec![stmt(StmtKind::Expr(m), span)], span };
        ex(ExprKind::If(Box::new(self.holds(bits(off, width), span)), then, Some(Box::new(self.stored_field(f, span)))), fty, span)
    }

    /// `R`'s value, the record's bits put in.
    fn whole(&self, span: Span, locals: &mut Vec<Local>) -> Expr {
        let rty = self.rty();
        let mut arms: Vec<Arm> = (0..self.lz.units.len())
            .map(|t| {
                let l = locals.len() as LocalId;
                locals.push(Local { name: "lazy".into(), ty: Ty::Bundle(self.lz.bundle), span, mutable: false });
                let mut packed = int(0, &rty, span);
                for (j, &f) in self.lz.mapping.iter().enumerate() {
                    let (off, _, fty) = &self.lz.fields[f as usize];
                    let x = ex(ExprKind::Field(Box::new(ex(ExprKind::Local(l), Ty::Bundle(self.lz.bundle), span)), j as u32), fty.clone(), span);
                    let x = bin(BinaryOp::Shl, cast(x, &rty), int(*off as u128, &rty, span), rty.clone());
                    packed = bin(BinaryOp::BitOr, packed, x, rty.clone());
                }
                let b = Block {
                    stmts: vec![
                        stmt(StmtKind::Let(LetTarget::Local(l), Some(self.call(t, span))), span),
                        stmt(StmtKind::Expr(packed), span),
                    ],
                    span,
                };
                Arm { patterns: vec![Pat::Value(t as i128 + 1)], body: ArmBody::Block(b), span }
            })
            .collect();
        arms.push(Arm { patterns: vec![Pat::Wildcard], body: ArmBody::Expr(int(0, &rty, span)), span });
        let rec = ex(ExprKind::Match(Box::new(self.tag(span)), arms), rty.clone(), span);
        let stored = self.reg(self.lz.reg, &rty, span);
        let keep = bin(BinaryOp::BitAnd, stored, ex(ExprKind::Unary(UnaryOp::BitNot, Box::new(self.mask(span))), rty.clone(), span), rty.clone());
        let then = Block {
            stmts: vec![stmt(StmtKind::Expr(bin(BinaryOp::BitOr, keep, bin(BinaryOp::BitAnd, rec, self.mask(span), rty.clone()), rty.clone())), span)],
            span,
        };
        ex(ExprKind::If(Box::new(self.holds(self.lz.vbits, span)), then, Some(Box::new(self.reg(self.lz.reg, &rty, span)))), rty, span)
    }

    /// Register field `f`, read.
    fn field(&self, f: u32, ty: &Ty, span: Span, locals: &mut Vec<Local>) -> Expr {
        let (off, width, _) = self.lz.fields[f as usize].clone();
        if bits(off, width) & self.lz.vbits == 0 {
            return self.stored_field(f, span);
        }
        if let Some(j) = self.lz.mapping.iter().position(|&g| g == f) {
            return self.view_field(j, span);
        }
        let rty = self.rty();
        let x = bin(BinaryOp::Shr, self.whole(span, locals), int(off as u128, &rty, span), rty.clone());
        let x = bin(BinaryOp::BitAnd, x, int(bits(0, width), &rty, span), rty);
        cast(x, ty)
    }

    /// The bits of `R` a place writes, if it is one of `R`'s.
    fn place_bits(&self, p: &Expr) -> Option<u128> {
        match &p.kind {
            ExprKind::Register(d) if *d == self.lz.reg => Some(bits(0, self.lz.w)),
            ExprKind::RegField(d, f) if *d == self.lz.reg => {
                let (off, width, _) = &self.lz.fields[*f as usize];
                Some(bits(*off, *width))
            }
            ExprKind::RegView(d, v) if *d == self.lz.reg => Some(self.views[*v as usize].iter().fold(0, |m, &f| {
                let (off, width, _) = &self.lz.fields[f as usize];
                m | bits(*off, *width)
            })),
            ExprKind::Field(b, j) => match &b.kind {
                ExprKind::RegView(d, v) if *d == self.lz.reg => {
                    let f = self.views[*v as usize][*j as usize];
                    let (off, width, _) = &self.lz.fields[f as usize];
                    Some(bits(*off, *width))
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn mentions_reg(&self, x: &Expr) -> bool {
        let mut found = false;
        let hidden: Vec<DefId> = self.lz.slots.iter().map(|s| s.0).chain([self.lz.tag, self.lz.mask, self.lz.reg]).collect();
        visit_expr(x, &mut |_| {}, &mut |e| {
            if let ExprKind::Register(d) | ExprKind::RegField(d, _) | ExprKind::RegView(d, _) = &e.kind {
                if hidden.contains(d) {
                    found = true;
                }
            }
        });
        found
    }

    /// `mask = mask & !b` (or `mask = 0`).
    fn take_back(&self, b: u128, span: Span) -> Stmt {
        let rty = self.rty();
        let all = bits(0, self.lz.w);
        let v = if b & all == all {
            int(0, &rty, span)
        } else {
            bin(BinaryOp::BitAnd, self.mask(span), int(!b & all, &rty, span), rty.clone())
        };
        stmt(StmtKind::Assign(self.mask(span), v), span)
    }

    /// The statements of `place = value` (value already rewritten).
    fn assign(&mut self, p: Expr, x: Expr, span: Span) -> Vec<Stmt> {
        let Some(b) = self.place_bits(&p) else {
            if self.mentions_reg(&p) {
                self.err = Some(format!("lazy view `{}`: a place this rewrite does not know writes the register", self.lz.reg_name));
            }
            return vec![stmt(StmtKind::Assign(p, x), span)];
        };
        if b & self.lz.vbits == 0 {
            return vec![stmt(StmtKind::Assign(p, x), span)];
        }
        if let (ExprKind::RegView(_, v), ExprKind::Call(u, args)) = (&p.kind, &x.kind) {
            if *v == self.view {
                if let Some(t) = self.lz.units.iter().position(|w| w == u) {
                    if !args.iter().any(|a| self.mentions_reg(a)) {
                        let mut out = Vec::new();
                        for (k, a) in args.iter().enumerate() {
                            let (d, st) = &self.lz.slots[k];
                            out.push(stmt(StmtKind::Assign(self.reg(*d, st, span), cast(a.clone(), st)), span));
                        }
                        out.push(stmt(StmtKind::Assign(self.tag(span), int(t as u128 + 1, &Ty::UInt(8), span)), span));
                        out.push(stmt(StmtKind::Assign(self.mask(span), int(self.lz.vbits, &self.rty(), span)), span));
                        return out;
                    }
                }
            }
        }
        // Written as stored: those bits are no longer the record's.
        vec![stmt(StmtKind::Assign(p, x), span), self.take_back(b & self.lz.vbits, span)]
    }

    fn block(&mut self, b: &mut Block, locals: &mut Vec<Local>) {
        let stmts = std::mem::take(&mut b.stmts);
        for s in stmts {
            self.stmt_into(s, locals, &mut b.stmts);
        }
    }

    fn stmt_into(&mut self, mut s: Stmt, locals: &mut Vec<Local>, out: &mut Vec<Stmt>) {
        match s.kind {
            StmtKind::Assign(p, mut x) => {
                let mut p = p;
                self.place(&mut p, locals);
                self.expr(&mut x, locals);
                out.extend(self.assign(p, x, s.span));
            }
            StmtKind::Given(pairs) => {
                let mut np = Vec::new();
                for (mut p, mut x) in pairs {
                    self.place(&mut p, locals);
                    self.expr(&mut x, locals);
                    for st in self.assign(p, x, s.span) {
                        if let StmtKind::Assign(a, b) = st.kind {
                            np.push((a, b));
                        }
                    }
                }
                out.push(stmt(StmtKind::Given(np), s.span));
            }
            _ => {
                self.stmt(&mut s, locals);
                out.push(s);
            }
        }
    }

    /// A statement in a position of its own (an `else`): as `stmt_into`,
    /// several statements made a block.
    fn one_stmt(&mut self, s: &mut Stmt, locals: &mut Vec<Local>) {
        let span = s.span;
        let taken = std::mem::replace(s, stmt(StmtKind::Error, span));
        let mut out = Vec::new();
        self.stmt_into(taken, locals, &mut out);
        *s = if out.len() == 1 {
            out.pop().unwrap()
        } else {
            stmt(StmtKind::Expr(ex(ExprKind::Block(Block { stmts: out, span }), Ty::Unit, span)), span)
        };
    }

    fn stmt(&mut self, s: &mut Stmt, locals: &mut Vec<Local>) {
        match &mut s.kind {
            StmtKind::Let(_, v) => {
                if let Some(v) = v {
                    self.expr(v, locals);
                }
            }
            StmtKind::Expr(x) | StmtKind::OperandWrite(_, x) | StmtKind::Assert(x, _) => self.expr(x, locals),
            StmtKind::If(c, t, el) => {
                self.expr(c, locals);
                self.block(t, locals);
                if let Some(el) = el {
                    self.one_stmt(el, locals);
                }
            }
            StmtKind::Match(x, arms) => {
                self.expr(x, locals);
                for a in arms {
                    self.arm(a, locals);
                }
            }
            StmtKind::For(_, _, _, b) | StmtKind::Loop(b) => self.block(b, locals),
            StmtKind::While(c, b) => {
                self.expr(c, locals);
                self.block(b, locals);
            }
            StmtKind::Return(v) => {
                if let Some(v) = v {
                    self.expr(v, locals);
                }
            }
            StmtKind::Expect(xs) | StmtKind::Raise(_, xs) | StmtKind::RunInstruction(_, xs) => {
                for x in xs {
                    self.expr(x, locals);
                }
            }
            StmtKind::SpaceWrite(_, _, a, b) => {
                self.expr(a, locals);
                self.expr(b, locals);
            }
            StmtKind::Emit { args, value, .. } => {
                for x in args {
                    self.expr(x, locals);
                }
                self.expr(value, locals);
            }
            StmtKind::Assign(..) | StmtKind::Given(..) => unreachable!("taken by stmt_into"),
            StmtKind::Unreachable(_)
            | StmtKind::RunBytes(_)
            | StmtKind::Halt
            | StmtKind::Decline
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Error => {}
        }
    }

    fn arm(&mut self, a: &mut Arm, locals: &mut Vec<Local>) {
        match &mut a.body {
            ArmBody::Expr(x) => self.expr(x, locals),
            ArmBody::Block(b) => self.block(b, locals),
        }
    }

    /// A place's own expressions (its indices), not the place.
    fn place(&mut self, p: &mut Expr, locals: &mut Vec<Local>) {
        match &mut p.kind {
            ExprKind::Register(_) | ExprKind::RegField(..) | ExprKind::RegView(..) | ExprKind::Mode(_) | ExprKind::Latch(_) | ExprKind::State(..) | ExprKind::Port(..) => {}
            ExprKind::Field(b, _) => self.place(b, locals),
            ExprKind::Index(b, i) => {
                self.place(b, locals);
                self.expr(i, locals);
            }
            ExprKind::SpaceCell(_, a) => self.expr(a, locals),
            ExprKind::KindSelect(_, xs) => {
                for x in xs {
                    self.expr(x, locals);
                }
            }
            _ => {
                if self.mentions_reg(p) {
                    self.err = Some(format!("lazy view `{}`: a place this rewrite does not know writes the register", self.lz.reg_name));
                }
            }
        }
    }

    fn expr(&mut self, x: &mut Expr, locals: &mut Vec<Local>) {
        let span = x.span;
        match &mut x.kind {
            ExprKind::Register(d) if *d == self.lz.reg => {
                *x = self.whole(span, locals);
                return;
            }
            ExprKind::RegField(d, f) if *d == self.lz.reg => {
                let f = *f;
                *x = self.field(f, &x.ty.clone(), span, locals);
                return;
            }
            ExprKind::RegView(d, v) if *d == self.lz.reg => {
                let Ty::Bundle(bd) = x.ty else { unreachable!() };
                let fs: Vec<u32> = self.views[*v as usize].clone();
                let parts = fs.iter().map(|&f| {
                    let t = self.lz.fields[f as usize].2.clone();
                    self.field(f, &t, span, locals)
                }).collect();
                *x = ex(ExprKind::BundleLit(bd, parts), x.ty.clone(), span);
                return;
            }
            ExprKind::Field(b, j) if matches!(&b.kind, ExprKind::RegView(d, _) if *d == self.lz.reg) => {
                let ExprKind::RegView(_, v) = b.kind else { unreachable!() };
                let f = self.views[v as usize][*j as usize];
                *x = self.field(f, &x.ty.clone(), span, locals);
                return;
            }
            _ => {}
        }
        match &mut x.kind {
            ExprKind::Unary(_, a)
            | ExprKind::Cast(a)
            | ExprKind::Field(a, _)
            | ExprKind::TupleField(a, _)
            | ExprKind::Slice(a, _, _)
            | ExprKind::ArrayRepeat(a, _)
            | ExprKind::OperandField(a, _)
            | ExprKind::OperandTail(a)
            | ExprKind::TailOperand(a, _)
            | ExprKind::SpaceRead(_, _, a)
            | ExprKind::PortClocks(_, a)
            | ExprKind::SpaceCell(_, a) => self.expr(a, locals),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::SpaceWrite(_, _, a, b) => {
                self.expr(a, locals);
                self.expr(b, locals);
            }
            ExprKind::Ternary(a, b, c) => {
                self.expr(a, locals);
                self.expr(b, locals);
                self.expr(c, locals);
            }
            ExprKind::Call(_, xs)
            | ExprKind::Builtin(_, xs)
            | ExprKind::BundleLit(_, xs)
            | ExprKind::Tuple(xs)
            | ExprKind::Array(xs)
            | ExprKind::KindSelect(_, xs)
            | ExprKind::FnCall(_, xs)
            | ExprKind::BusCall(_, _, xs)
            | ExprKind::SignalLevel(_, _, xs)
            | ExprKind::ModelFnCall(_, xs) => {
                for c in xs {
                    self.expr(c, locals);
                }
            }
            ExprKind::Match(s, arms) => {
                self.expr(s, locals);
                for a in arms {
                    self.arm(a, locals);
                }
            }
            ExprKind::If(c, t, el) => {
                self.expr(c, locals);
                self.block(t, locals);
                if let Some(el) = el {
                    self.expr(el, locals);
                }
            }
            ExprKind::Block(b) => self.block(b, locals),
            _ => {}
        }
    }
}
