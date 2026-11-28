//! The model backend for a `system`: one Rust struct per component model,
//! a ports trait per component (the transactions it starts and the signals
//! it drives), and the system that links them.
//!
//! Shape of the generated system, for one processor:
//!
//! - `Board` owns every component model (the processor's too), the signal
//!   levels and the time. It implements the interpreter's `Bus`, so the
//!   processor is `Isa<Board>` and every isa space access runs the
//!   processor model's space handlers, whose bus calls decode the address
//!   and run the responding device's handler.
//! - Time is an integer count of the system's base unit. A transaction
//!   charges its bus's clock period times (base cycles + the responder's
//!   `wait`).
//! - Devices catch up lazily: before a transaction reaches a device, and
//!   after every instruction, its `on tick` runs with the cycles of its
//!   clock that elapsed since the last call.
//! - `emit` sets a signal level at once and queues an edge; edges are
//!   delivered to the observing ports after each instruction.
//!
//! Devices that master buses (a DMA controller, a bridge such as the AT's
//! bus controller) get a context holding the devices they can reach, so
//! their transactions run the responders' handlers too; a transaction on
//! a port that is not attached finds nothing (open bus).

use std::fmt::Write as _;

use machine_sema::hir::{self, HandlerKind, PortKind, SystemInfo, WireDriver};
use machine_sema::program::DefId;
use machine_sema::ty::Ty;

use super::{ident, mask_literal, native, Cx, Gen, GenError, R};

pub(super) fn comp_info(hir: &hir::Hir, def: DefId) -> R<&hir::ComponentInfo> {
    hir.components
        .iter()
        .find(|c| c.def == def)
        .ok_or_else(|| GenError::new("component was not checked (errors earlier)"))
}

/// Whether a component's model steps its isa's processor itself (`step_processor`):
/// it is then a device with a processor in it, not the system's processor.
pub(super) fn steps_processor(comp: &hir::ComponentInfo) -> bool {
    let Some(model) = comp.model.as_ref() else { return false };
    let mut found = false;
    let mut on_expr = |e: &hir::Expr| {
        if matches!(&e.kind, hir::ExprKind::Builtin(machine_sema::builtins::Builtin::Run, _)) {
            found = true;
        }
    };
    for h in &model.handlers {
        hir::visit_block(&h.body, &mut |_| {}, &mut on_expr);
    }
    for f in &model.fns {
        hir::visit_block(&f.body, &mut |_| {}, &mut on_expr);
    }
    found
}

/// The index of the system's one processor instance: the component with an
/// isa that does not step it itself.
pub(super) fn processor(hir: &hir::Hir, sys: &SystemInfo) -> R<usize> {
    let mut found = Vec::new();
    for (i, c) in sys.components.iter().enumerate() {
        let ci = comp_info(hir, c.component)?;
        if ci.isa.is_some() && !steps_processor(ci) {
            found.push(i);
        }
    }
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(GenError::new(format!(
            "system `{}` has no processor; the model backend runs a system around one processor",
            sys.name
        ))),
        _ => Err(GenError::new(format!(
            "system `{}` has several processors that nothing steps; the model backend runs a system around one, and the others are stepped by their components (`step_processor`)",
            sys.name
        ))),
    }
}

fn method_tick(comp: &hir::ComponentInfo, clock: Option<u32>) -> String {
    match clock {
        None => "on_tick".into(),
        Some(p) => format!("on_tick_{}", ident(&comp.ports[p as usize].name)),
    }
}

/// A signal's level array: one `bool` per value of its (single, small)
/// parameter.
fn signal_lines(g: &Gen, s: &hir::SignalInfo) -> R<(usize, Option<String>)> {
    match s.params.as_slice() {
        [] => Ok((1, None)),
        [(_, ty)] => {
            let bits = match ty {
                Ty::UInt(b) => *b,
                Ty::Enum(d) => g.enums[d].width,
                _ => 99,
            };
            if bits > 8 {
                return Err(GenError::new(format!(
                    "signal `{}`: the model backend supports signals with no parameter or one of at most 8 bits",
                    s.name
                )));
            }
            Ok((1usize << bits, Some(g.rty(ty)?)))
        }
        _ => Err(GenError::new(format!(
            "signal `{}`: the model backend supports signals with at most one parameter",
            s.name
        ))),
    }
}

struct Inst<'h> {
    name: String,
    comp: &'h hir::ComponentInfo,
    model: &'h hir::ModelBody,
    sys: &'h hir::SystemComponent,
}

fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// The system's time unit and its clocks' periods in it.
///
/// Time moves by the processor's clock and the buses' (a step's cycles, a
/// transaction's): the unit is the longest of which each of those periods
/// is a whole number, so the time is a count of it, in 64 bits. A clock
/// that only ticks a device has a period of `num / den` units, not whole
/// in general (a dot clock beside the processor's): the device is caught
/// up by that ratio, with what is left over kept (`catch_up_*`), so every
/// tick falls where it does in the finest unit all the clocks share.
///
/// The unit in seconds (`num / den`), and each clock's period (`num /
/// den` units).
pub(super) fn time_unit(sys: &SystemInfo, proc_idx: usize) -> R<((u128, u128), Vec<(u64, u64)>)> {
    let too_fine = || GenError::new("the system's clocks need a time unit too fine for this generator (a period's ratio past 32 bits)");
    let mut moving: Vec<usize> = sys.components[proc_idx].clocks.iter().map(|c| c.1 as usize).collect();
    moving.extend(sys.buses.iter().map(|b| b.clock as usize));
    if moving.is_empty() {
        moving.extend(0..sys.clocks.len());
    }
    // A period is hz_den / hz_num seconds. The unit: gcd of the moving
    // clocks' periods = gcd(hz_den_i * L / hz_num_i) / L, L = lcm(hz_num_i).
    let mut l: u128 = 1;
    for &i in &moving {
        let n = sys.clocks[i].hz_num;
        l = (l / gcd(l, n)).checked_mul(n).ok_or_else(too_fine)?;
    }
    let mut g: u128 = 0;
    for &i in &moving {
        let c = &sys.clocks[i];
        g = gcd(g, c.hz_den.checked_mul(l / c.hz_num).ok_or_else(too_fine)?);
    }
    let (g, l) = if g == 0 { (1, 1) } else { (g / gcd(g, l), l / gcd(g, l)) };
    // A clock's period in units: (hz_den / hz_num) / (g / l).
    let mut periods = Vec::new();
    for c in &sys.clocks {
        let (n, d) = (c.hz_den.checked_mul(l).ok_or_else(too_fine)?, c.hz_num.checked_mul(g).ok_or_else(too_fine)?);
        let k = gcd(n, d);
        let (n, d) = (n / k, d / k);
        if n >= 1 << 32 || d >= 1 << 31 {
            return Err(too_fine());
        }
        periods.push((n as u64, d as u64));
    }
    Ok(((g, l), periods))
}

impl<'a> Gen<'a> {
    /// What of an observable is hashed: its values as `u128`s (the model
    /// `recv`), and the bytes of each.
    fn observe_values(&self, model: &hir::ModelBody, what: &hir::Observed, recv: &str, name: &str) -> R<(String, usize)> {
        let bytes = |t: &Ty| -> R<usize> {
            let (n, _, _) = self.int_shape(t).ok_or_else(|| GenError::new(format!("observable `{name}`: not a number, a bool or an array of them")))?;
            Ok((native(n, false).0 as usize).div_ceil(8))
        };
        Ok(match what {
            hir::Observed::Now => ("[now].into_iter()".to_string(), 16),
            hir::Observed::Mem(_, m) => {
                let mm = &model.mems[*m as usize];
                (format!("{recv}.{}.iter().map(|v| *v as u128)", ident(&mm.name)), bytes(&mm.elem)?)
            }
            hir::Observed::State(_, s) => {
                let st = &model.states[*s as usize];
                match &st.ty {
                    Ty::Array(e, _) => (format!("{recv}.{}.iter().map(|v| *v as u128)", ident(&st.name)), bytes(e)?),
                    t => (format!("[{recv}.{} as u128].into_iter()", ident(&st.name)), bytes(t)?),
                }
            }
        })
    }

    /// `media` memories (SPEC 12.2): after a write to one, its block is
    /// marked written.
    pub(super) fn plan_media(&self, sys: &SystemInfo) -> R<()> {
        let mut hooks = self.observe_hooks.borrow_mut();
        let mut seen: Vec<DefId> = Vec::new();
        for c in &sys.components {
            if seen.contains(&c.component) {
                continue;
            }
            seen.push(c.component);
            let comp = comp_info(self.hir, c.component)?;
            let Some(model) = &comp.model else { continue };
            for (m, mem) in model.mems.iter().enumerate() {
                if mem.media {
                    hooks.entry((comp.def, true, m as u32)).or_default().push_str(&format!("{{ let i = @I@; rt::state::media_wrote(&mut @R@.{}_written, i); }}\n", ident(&mem.name)));
                }
            }
        }
        Ok(())
    }

    /// The system's `observe` triggers (SPEC 12.1): after an assignment to
    /// a trigger's state, the observable's snapshot into its component's
    /// log; after a write to an observed memory, the value.
    pub(super) fn plan_observe(&self, sys: &SystemInfo) -> R<()> {
        let mut hooks = self.observe_hooks.borrow_mut();
        for (k, o) in sys.observes.iter().enumerate() {
            let inst = match (&o.at, &o.what) {
                (hir::ObservedAt::Halt, _) | (_, hir::Observed::Now) => continue,
                (_, hir::Observed::State(ii, _) | hir::Observed::Mem(ii, _)) => *ii,
            };
            let comp = comp_info(self.hir, sys.components[inst as usize].component)?;
            let model = comp.model.as_ref().ok_or_else(|| GenError::new(format!("observable `{}`: its component has no model", o.name)))?;
            let (values, bytes) = self.observe_values(model, &o.what, "@R@", &o.name)?;
            let (key, code) = match (&o.at, &o.what) {
                (hir::ObservedAt::State(_, s), _) => ((comp.def, false, *s), format!("@R@.observed.snap({k}, {values}, {bytes}, {}, {});\n", o.by, o.cell)),
                (hir::ObservedAt::Write, hir::Observed::Mem(_, m)) => ((comp.def, true, *m), format!("@R@.observed.wrote({k}, (@V@) as u128, {bytes});\n")),
                _ => continue,
            };
            hooks.entry(key).or_default().push_str(&code);
        }
        Ok(())
    }

    pub(super) fn default_value(&self, ty: &Ty) -> R<String> {
        Ok(match ty {
            Ty::Bool => "false".into(),
            Ty::Bundle(_) => format!("{}::default()", self.rty(ty)?),
            Ty::Array(t, n) => format!("[{}; {n}]", self.default_value(t)?),
            Ty::Tuple(items) => {
                let parts: R<Vec<String>> =
                    items.iter().map(|(_, t)| self.default_value(t)).collect();
                format!("({},)", parts?.join(", "))
            }
            _ => "0".into(),
        })
    }

    /// The value an unanswered read returns: all ones.
    fn open_value(&self, ty: &Ty) -> R<String> {
        Ok(match ty {
            Ty::UInt(b) => mask_literal(*b, native(*b, false).1),
            Ty::Enum(d) => {
                let w = self.enums[d].width;
                mask_literal(w, native(w, false).1)
            }
            Ty::Bool => "true".into(),
            other => self.default_value(other)?,
        })
    }

    fn bus(&self, def: DefId) -> R<&'a hir::BusInfo> {
        self.hir
            .buses
            .iter()
            .find(|b| b.def == def)
            .ok_or_else(|| GenError::new("bus was not checked (errors earlier)"))
    }

    /// The parameter list of a transaction or signal, as Rust.
    fn params_text(&self, ps: &[(String, Ty)]) -> R<String> {
        let v: R<Vec<String>> = ps
            .iter()
            .map(|(n, t)| Ok(format!("{}: {}", ident(n), self.rty(t)?)))
            .collect();
        Ok(v?.join(", "))
    }

    /// The signals a component may drive through a bus port.
    fn drivable(info: &'a hir::BusInfo, role: u32) -> impl Iterator<Item = &'a hir::SignalInfo> {
        info.signals
            .iter()
            .filter(move |s| !matches!(s.driver, WireDriver::Role(r) if r != role))
    }

    /// The ports trait and the model struct of one component.
    fn emit_component(&mut self, comp: &hir::ComponentInfo) -> R<()> {
        let name = ident(&comp.name);
        let model = comp.model.as_ref().unwrap();
        // `memo fn`s (SPEC 8.3b): number the state and memories they read.
        let memo = model.memo.as_ref();
        *self.memo_cur.borrow_mut() = memo.map(|m| crate::gen::MemoCur {
            states: m.states.iter().enumerate().map(|(k, i)| (*i, k as u32)).collect(),
            mems: m.mems.iter().enumerate().map(|(k, i)| (*i, k as u8)).collect(),
        });
        if memo.is_some_and(|m| m.states.len() > 64 || m.mems.len() > 255) {
            return Err(GenError::new(format!("`{}`: memo fns read more than 64 state variables", comp.name)));
        }

        // The ports trait.
        let mut t = format!(
            "/// What a `{name}` model reaches through its ports. Every method has a\n/// default (nothing attached: open bus, low levels, emits go nowhere), so a\n/// hand-written context overrides only what it observes.\npub trait {name}Ports {{\n    /// `steady(mask, n, clock)` in the model: whether the read being\n    /// answered was asked how long it holds, and its answer: the bits\n    /// `mask` hold for `n` more ticks of its `clock`th clock.\n    fn steady_asked(&mut self) -> bool {{ false }}\n    #[allow(unused_variables)]\n    fn steady(&mut self, mask: u32, n: u64, clock: u32) {{}}\n"
        );
        for p in &comp.ports {
            if let PortKind::Bus { .. } = p.kind {
                let _ = writeln!(
                    t,
                    "    /// `{0}.clocks(n)`: `n` of this component's clock periods in\n    /// clocks of the bus on `{0}`, rounded up (unattached: `n`).\n    fn clocks_{1}(&mut self, n: u32) -> u32 {{ n }}",
                    p.name,
                    ident(&p.name)
                );
            }
            let wire = match &p.kind {
                PortKind::In(ty) | PortKind::AsyncIn(ty) => Some((ty, false)),
                PortKind::Out(ty) => Some((ty, true)),
                _ => None,
            };
            if let Some((ty, out)) = wire {
                let rt = self.rty(ty)?;
                let _ = writeln!(
                    t,
                    "    /// The level on wire port `{0}`.\n    fn read_{1}(&mut self) -> {rt} {{ Default::default() }}",
                    p.name,
                    ident(&p.name)
                );
                if out {
                    let _ = writeln!(
                        t,
                        "    /// Drive output `{0}`.\n    #[allow(unused_variables)]\n    fn write_{1}(&mut self, value: {rt}) {{}}",
                        p.name,
                        ident(&p.name)
                    );
                }
            }
            let PortKind::Bus { bus, role } = p.kind else {
                continue;
            };
            let info = self.bus(bus)?;
            if role == 0 {
                for tr in &info.transactions {
                    let (ret, open) = match &tr.ret {
                        Some(r @ Ty::Tuple(items)) => {
                            let vals: R<Vec<String>> =
                                items.iter().map(|(_, t)| self.open_value(t)).collect();
                            (self.rty(r)?, format!("({},)", vals?.join(", ")))
                        }
                        _ => ("()".into(), "()".into()),
                    };
                    let _ = writeln!(
                        t,
                        "    #[allow(unused_variables)]\n    fn {}_{}(&mut self, {}) -> {ret} {{ {open} }}",
                        ident(&p.name),
                        ident(&tr.name),
                        self.params_text(&tr.params)?
                    );
                }
            }
            for s in &info.signals {
                let _ = writeln!(
                    t,
                    "    /// The current level of signal `{}`.\n    #[allow(unused_variables)]\n    fn level_{}_{}(&mut self, {}) -> bool {{ false }}",
                    s.name,
                    ident(&p.name),
                    ident(&s.name),
                    self.params_text(&s.params)?
                );
            }
            for s in Self::drivable(info, role) {
                let mut ps = self.params_text(&s.params)?;
                if !ps.is_empty() {
                    ps.push_str(", ");
                }
                let _ = writeln!(
                    t,
                    "    #[allow(unused_variables)]\n    fn emit_{}_{}(&mut self, {ps}value: bool) {{}}",
                    ident(&p.name),
                    ident(&s.name)
                );
            }
        }
        t.push_str("}\n");
        self.out.push_str(&t);

        // The struct, with the compiler's view of its state: what writes
        // each piece (SPEC 8.3b).
        let mut st = format!("/// The `{}` model. Its state, by what writes it:\n", comp.name);
        for u in &model.state_use {
            let who = if u.writers.is_empty() { "the host only".to_string() } else { u.writers.join(", ") };
            let memo = if u.memo_reads { "; read by memo fns" } else { "" };
            let _ = writeln!(st, "/// - `{}`{}: {who}{memo}", u.name, if u.mem { " (mem)" } else { "" });
        }
        st.push_str("#[derive(Clone, Debug)]\n");
        let _ = writeln!(st, "pub struct {name} {{");
        for s in &model.states {
            let _ = writeln!(st, "    pub {}: {},", ident(&s.name), self.rty(&s.ty)?);
        }
        for m in &model.mems {
            let _ = writeln!(
                st,
                "    pub {}: Vec<{}>,",
                ident(&m.name),
                self.rty(&m.elem)?
            );
            if self.trace.is_some() && m.direct.is_some() {
                let _ = writeln!(st, "    /// The trace core's code pages of `{}`: per 4 KB page, which 128-byte\n    /// blocks hold recorded code, and writes to them; and those writes in\n    /// all. Per block, the page's write count its last write made (a run\n    /// recorded at a later count holds while none of its blocks is written).\n    /// Per byte, whether it is recorded code: a write into a block of code\n    /// to a byte that is not (a variable beside the code) is no code write.\n    pub {}_code: Vec<u32>,\n    pub {}_cbits: Vec<u64>,\n    pub {}_stamps: Vec<u32>,\n    pub {}_writes: u64,\n    pub {}_hits: Vec<u32>,", m.name, ident(&m.name), ident(&m.name), ident(&m.name), ident(&m.name), ident(&m.name));
            }
        }
        for m in model.mems.iter().filter(|m| m.media) {
            let _ = writeln!(st, "    /// The blocks of `{0}` (media: the host's) written since it was filled.\n    pub {1}_written: Vec<u64>,", m.name, ident(&m.name));
        }
        let observed = self.observe_hooks.borrow().iter().any(|(k, code)| k.0 == comp.def && code.contains("observed"));
        if observed {
            st.push_str("    /// What the system's `observe` triggers recorded here.\n    pub observed: rt::observe::Log,\n");
        }
        let mut memo_init = String::new();
        if observed {
            memo_init.push_str("            observed: rt::observe::Log::default(),\n");
        }
        for m in model.mems.iter().filter(|m| m.media) {
            let _ = writeln!(memo_init, "            {}_written: rt::state::media_bitmap({}),", ident(&m.name), m.len);
        }
        // A host may take a kernel's invocations (SPEC 12.4): where the
        // model invokes one, the host's fn is called with which kernel and
        // its arguments, and the elements are not made here.
        if !model.kernels.is_empty() {
            let _ = writeln!(st, "    /// A host that makes this component's kernels itself: called where the\n    /// model invokes one, with the kernel's number and its arguments; the\n    /// kernel's elements are then not made here.\n    pub kernel_hook: Option<{name}KernelHook>,");
            memo_init.push_str("            kernel_hook: None,\n");
            let _ = writeln!(self.out, "/// A host's fn for `{name}`'s kernels (`{name}::kernel_hook`).\n#[derive(Clone, Copy)]\npub struct {name}KernelHook(pub fn(&mut {name}, u32, &[u32]));\nimpl std::fmt::Debug for {name}KernelHook {{\n    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{ f.write_str(\"KernelHook\") }}\n}}");
        }
        if let Some(mi) = memo {
            let _ = writeln!(st, "    /// `memo fn`s: the version counter, the versions of the state and\n    /// memory blocks they read, what the running call reads, and each\n    /// fn's calls by arguments.\n    pub memo_epoch: u64,\n    pub memo_ver: [u64; {}],\n    pub memo_blocks: Vec<Vec<u64>>,\n    pub memo_all: Vec<u64>,\n    pub memo_rec: rt::memo::Rec,", mi.states.len());
            let _ = write!(memo_init, "            memo_epoch: 0,\n            memo_ver: [0; {}],\n            memo_blocks: vec![", mi.states.len());
            for &m in &mi.mems {
                let len = model.mems[m as usize].len;
                let _ = write!(memo_init, "vec![0; {}], ", len.div_ceil(64));
            }
            let _ = writeln!(memo_init, "],\n            memo_all: vec![0; {}],\n            memo_rec: rt::memo::Rec::default(),", mi.mems.len());
            for &f in &mi.fns {
                let f = &model.fns[f as usize];
                let key: R<Vec<String>> = f.params.iter().map(|p| self.rty(&f.locals[*p as usize].ty)).collect();
                let _ = writeln!(st, "    pub memo_{}: rt::memo::Map<({},)>,", ident(&f.name), key?.join(", "));
                let _ = writeln!(memo_init, "            memo_{}: rt::memo::Map::default(),", ident(&f.name));
            }
        }
        // A component that steps a processor holds it, parked on plain
        // memory between its runs.
        let stepped = self.stepped.iter().find(|s| s.0 == comp.def).cloned();
        if let Some((_, isa, module)) = &stepped {
            let iname = ident(&self.prog.item_name(*isa));
            let _ = writeln!(st, "    /// The processor this component steps (`step_processor`): parked between runs.\n    pub core: Option<{module}::{iname}<{module}::Flat>>,");
            let _ = writeln!(memo_init, "            core: Some({module}::{iname}::new()),");
        }
        st.push_str("}\n");
        let _ = write!(
            st,
            "impl {name} {{\n    pub fn new() -> {name} {{\n        let mut s = {name} {{\n"
        );
        for s in &model.states {
            let _ = writeln!(
                st,
                "            {}: {},",
                ident(&s.name),
                self.default_value(&s.ty)?
            );
        }
        for m in &model.mems {
            let _ = writeln!(
                st,
                "            {}: vec![{}; {}],",
                ident(&m.name),
                self.default_value(&m.elem)?,
                m.len
            );
            if self.trace.is_some() && m.direct.is_some() {
                let _ = writeln!(st, "            {}_code: vec![0; {}],\n            {}_cbits: vec![0; {}],\n            {}_stamps: vec![0; {}],\n            {}_writes: 0,\n            {}_hits: vec![0; {}],", ident(&m.name), m.len.div_ceil(4096), ident(&m.name), m.len.div_ceil(4096) * 64, ident(&m.name), m.len.div_ceil(4096), ident(&m.name), ident(&m.name), m.len.div_ceil(4096) * 32);
            }
        }
        st.push_str(&memo_init);
        st.push_str("        };\n");
        let cx = Cx {
            locals: &model.init_locals,
            fallible: false,
            recv: "s",
            ops: None,
            comp: Some(comp),
            opt: false,
        };
        // `derived mem`s whole (they read memories, at hand already), then
        // the states in order (a derived state after what it reads).
        for m in &model.mems {
            if let Some(d) = &m.derived {
                let _ = writeln!(
                    st,
                    "        for i in 0..{} {{ let {} = i as u32; s.{}[i] = {}; }}",
                    m.len,
                    self.local_name(&cx, d.index),
                    ident(&m.name),
                    self.expr(&cx, &d.expr)?
                );
            }
        }
        for s in &model.states {
            if let Some(init) = &s.init {
                let _ = writeln!(
                    st,
                    "        s.{} = {};",
                    ident(&s.name),
                    self.expr(&cx, init)?
                );
            }
        }
        st.push_str("        s\n    }\n");
        if let Some(mi) = memo {
            let mut clears = String::new();
            for &f in &mi.fns {
                let _ = write!(clears, " self.memo_{}.clear();", ident(&model.fns[f as usize].name));
            }
            let _ = write!(
                st,
                "    /// A new version for a write to state a `memo fn` reads.\n    #[inline]\n    pub fn memo_bump(&mut self) -> u64 {{\n        self.memo_epoch += 1;\n        self.memo_epoch\n    }}\n    /// Forget every `memo fn` call: after the embedding program writes\n    /// state or memory directly.\n    pub fn memo_clear(&mut self) {{{clears} }}\n"
            );
        }

        // The bus's way through a model: the fns that start transactions,
        // those a handler that starts them calls, and what they call in
        // turn. Always inlined (with the transaction and space handlers),
        // so a flattened access is one function the compiler folds: called
        // apart, each layer's lanes, checks and time were made at run time.
        let calls_of = |b: &hir::Block| -> Vec<u32> {
            let mut v = Vec::new();
            hir::visit_block(b, &mut |_| {}, &mut |x| {
                if let hir::ExprKind::ModelFnCall(i, _) = &x.kind {
                    v.push(*i);
                }
            });
            v
        };
        let mut bus_fns: Vec<u32> = model.fns.iter().enumerate().filter(|(_, f)| f.starts_transaction).map(|(i, _)| i as u32).collect();
        for h in &model.handlers {
            if matches!(h.kind, HandlerKind::Transaction { .. } | HandlerKind::SpaceRead { .. } | HandlerKind::SpaceWrite { .. }) {
                let mut e = Effects::default();
                self.effects(model, &h.body, None, &mut e, &mut Vec::new());
                if e.bus {
                    bus_fns.extend(calls_of(&h.body));
                }
            }
        }
        let mut k = 0;
        while k < bus_fns.len() {
            for c in calls_of(&model.fns[bus_fns[k] as usize].body) {
                if !bus_fns.contains(&c) {
                    bus_fns.push(c);
                }
            }
            k += 1;
        }
        for (fi, f) in model.fns.iter().enumerate() {
            let is_memo = memo.is_some_and(|m| m.fns.contains(&(fi as u32)));
            let rec_copy = memo.is_some_and(|m| m.reach.contains(&(fi as u32)));
            let cx = Cx {
                locals: &f.locals,
                fallible: false,
                recv: "self",
                ops: None,
                comp: Some(comp),
                opt: false,
            };
            let mut ps = String::new();
            for p in &f.params {
                let _ = write!(
                    ps,
                    ", {}: {}",
                    self.local_name(&cx, *p),
                    self.rty(&f.locals[*p as usize].ty)?
                );
            }
            let (ret, tail) = match f.ret {
                Ty::Unit => (String::new(), ""),
                ref t => (format!(" -> {}", self.rty(t)?), "        #[allow(unreachable_code)]\n        { unreachable!(\"fn fell off its end\") }\n"),
            };
            let fname = ident(&f.name);
            if !is_memo {
                let mut body = self.block_stmts(&cx, &f.body)?;
                // (A kernel's fn that makes every element: handed to the host that asked.)
                if let Some(k) = model.kernels.iter().position(|k| k.run as usize == fi) {
                    let args: Vec<String> = f.params.iter().map(|p| format!("{} as u32", self.local_name(&cx, *p))).collect();
                    body = format!("if let Some(h) = self.kernel_hook {{ (h.0)(self, {k}u32, &[{}]); return; }}\n{body}", args.join(", "));
                }
                let _ = write!(
                    st,
                    "    /// `fn {}` of the model.\n{}    pub fn fn_{fname}<P: {name}Ports>(&mut self, ctx: &mut P{ps}){ret} {{\n{body}{tail}    }}\n",
                    f.name,
                    // (On the bus's way through: above.)
                    if bus_fns.contains(&(fi as u32)) { "    #[inline(always)]\n" } else { "" }
                );
            }
            if rec_copy {
                self.memo_rec.set(true);
                let body = self.block_stmts(&cx, &f.body);
                self.memo_rec.set(false);
                let body = body?;
                let _ = write!(
                    st,
                    "    /// `fn {}`, recording what it reads for a `memo fn`.\n    #[allow(dead_code)]\n    fn fn_{fname}_rec<P: {name}Ports>(&mut self, ctx: &mut P{ps}){ret} {{\n{body}{tail}    }}\n",
                    f.name
                );
            }
            if is_memo {
                let args: Vec<String> = f.params.iter().map(|p| self.local_name(&cx, *p)).collect();
                let key = format!("({},)", args.join(", "));
                let pass: String = args.iter().map(|a| format!(", {a}")).collect();
                let _ = write!(
                    st,
                    "    /// `memo fn {0}` of the model: skipped while what its last call with\n    /// these arguments read is unchanged.\n    pub fn fn_{fname}<P: {name}Ports>(&mut self, ctx: &mut P{ps}) {{\n        let key = {key};\n        if let Some(e) = self.memo_{fname}.get_mut(&key) {{\n            let (ver, blocks, all) = (&self.memo_ver, &self.memo_blocks, &self.memo_all);\n            if e.check(self.memo_epoch, |k| ver[k as usize], |m| (&blocks[m as usize][..], all[m as usize])) {{\n                return;\n            }}\n        }}\n        let outer = std::mem::take(&mut self.memo_rec);\n        self.fn_{fname}_rec(ctx{pass});\n        let rec = std::mem::replace(&mut self.memo_rec, outer);\n        self.memo_{fname}.insert(key, rt::memo::Entry {{ at: self.memo_epoch, vars: rec.vars, ranges: rec.ranges }});\n    }}\n",
                    f.name
                );
            }
        }
        for h in &model.handlers {
            // A transaction handler returns `None` when it declines.
            let opt = matches!(h.kind, HandlerKind::Transaction { .. });
            let cx = Cx {
                locals: &h.locals,
                fallible: false,
                recv: "self",
                ops: None,
                comp: Some(comp),
                opt,
            };
            let mname = match &h.kind {
                HandlerKind::Reset => "on_reset".to_string(),
                HandlerKind::Tick { clock } => method_tick(comp, *clock),
                HandlerKind::Transaction { port, transaction } => format!(
                    "on_{}_{}",
                    ident(&comp.ports[*port as usize].name),
                    ident(&self.prog.item_name(*transaction))
                ),
                HandlerKind::Signal { port, signal } => format!(
                    "on_{}_{}",
                    ident(&comp.ports[*port as usize].name),
                    ident(&self.prog.item_name(*signal))
                ),
                HandlerKind::SpaceRead { space, bits } => {
                    format!("{}_read_u{bits}", ident(&self.prog.item_name(*space)))
                }
                HandlerKind::SpaceWrite { space, bits } => {
                    format!("{}_write_u{bits}", ident(&self.prog.item_name(*space)))
                }
                HandlerKind::SpaceFetch { space, bits } => {
                    format!("{}_fetch_u{bits}", ident(&self.prog.item_name(*space)))
                }
                HandlerKind::SpaceAddress { space } => {
                    format!("{}_address", ident(&self.prog.item_name(*space)))
                }
                HandlerKind::Extern { def } => format!("ext_{}", ident(&self.prog.item_name(*def))),
                HandlerKind::Input { port } => {
                    format!("on_{}", ident(&comp.ports[*port as usize].name))
                }
                HandlerKind::Retire => "on_retire".to_string(),
            };
            let mut ps = String::new();
            for p in &h.params {
                let _ = write!(
                    ps,
                    ", {}: {}",
                    self.local_name(&cx, *p),
                    self.rty(&h.locals[*p as usize].ty)?
                );
            }
            let body = self.block_stmts(&cx, &h.body)?;
            let (ret, tail) = match h.ret {
                Ty::Unit => (String::new(), ""),
                ref t if opt => (format!(" -> Option<{}>", self.rty(t)?), "        #[allow(unreachable_code)]\n        { unreachable!(\"handler fell off its end\") }\n"),
                ref t => (format!(" -> {}", self.rty(t)?), "        #[allow(unreachable_code)]\n        { unreachable!(\"handler fell off its end\") }\n"),
            };
            // (A transaction's or a space access's handler: inlined, as
            // above; a device's ends the way.)
            let inl = if matches!(h.kind, HandlerKind::Transaction { .. } | HandlerKind::SpaceRead { .. } | HandlerKind::SpaceWrite { .. }) { "    #[inline(always)]\n" } else { "" };
            let _ = write!(
                st,
                "{inl}    pub fn {mname}<P: {name}Ports>(&mut self, ctx: &mut P{ps}){ret} {{\n{body}{tail}    }}\n"
            );
        }
        st.push_str("}\n");
        // A saved state holds its states and memories (SPEC 12.2): not what
        // a build keeps beside them (memos, logs, code marks).
        // (Of a `media` memory, the blocks written since the host filled
        // it: loaded over the same media.)
        let mut save = String::new();
        let mut load: Vec<String> = Vec::new();
        for s in &model.states {
            let _ = write!(save, " self.{}.save(out);", ident(&s.name));
            load.push(format!("self.{}.load(inp)", ident(&s.name)));
        }
        for m in &model.mems {
            let n = ident(&m.name);
            if m.media {
                let _ = write!(save, " rt::state::save_media(&self.{n}, &self.{n}_written, out);");
                load.push(format!("rt::state::load_media(&mut self.{n}, &mut self.{n}_written, inp)"));
            } else {
                let _ = write!(save, " self.{n}.save(out);");
                load.push(format!("self.{n}.load(inp)"));
            }
        }
        if let Some((_, isa, module)) = &stepped {
            save.push_str(" if let Some(c) = self.core.as_ref() { c.save_core(out); }");
            load.push("self.core.as_mut().is_some_and(|c| c.load_core(inp))".to_string());
            let s = self.stepped_bus(comp, *isa, module)?;
            st.push_str(&s);
        }
        let load = if load.is_empty() { "true".to_string() } else { load.join(" && ") };
        let _ = writeln!(st, "impl rt::state::Save for {name} {{\n    fn save(&self, out: &mut Vec<u8>) {{{save} let _ = out; }}\n    fn load(&mut self, inp: &mut &[u8]) -> bool {{ let _ = &inp; {load} }}\n}}");
        self.out.push_str(&st);
        *self.memo_cur.borrow_mut() = None;
        Ok(())
    }

    pub(super) fn emit_system(
        &mut self,
        sys: &'a SystemInfo,
        proc_idx: usize,
        profile: Option<&str>,
    ) -> R<()> {
        let hir = self.hir;
        // What this backend generates.
        let prof = match profile {
            None => None,
            Some(p) => Some(sys.profiles.iter().find(|q| q.name == p).ok_or_else(|| {
                let names: Vec<&str> = sys.profiles.iter().map(|q| q.name.as_str()).collect();
                GenError::new(format!(
                    "system `{}` has no profile `{p}` (profiles: {})",
                    sys.name,
                    names.join(", ")
                ))
            })?),
        };
        let mut insts: Vec<Inst> = Vec::new();
        for c in &sys.components {
            let comp = comp_info(hir, c.component)?;
            if let Some(p) = prof {
                if let Some((path, _)) = p.overrides.iter().find(|(path, _)| {
                    path.contains('.') && path.starts_with(&format!("{}.", c.name))
                }) {
                    return Err(GenError::new(format!(
                        "profile `{}`: levels for sub-components (`{path}`) are not generated yet",
                        p.name
                    )));
                }
                let level = p
                    .overrides
                    .iter()
                    .find(|(path, _)| *path == c.name)
                    .map(|(_, l)| *l)
                    .unwrap_or(p.default);
                if level != hir::Level::Model {
                    return Err(GenError::new(format!(
                        "profile `{}` runs `{}` at the rtl level; the model backend generates model bodies only",
                        p.name, c.name
                    )));
                }
            }
            let Some(model) = comp.model.as_ref() else {
                return Err(GenError::new(format!(
                    "`{}` ({}) has no model body; running rtl in the model backend is not supported yet",
                    c.name, comp.name
                )));
            };
            insts.push(Inst {
                name: c.name.clone(),
                comp,
                model,
                sys: c,
            });
        }
        for b in &sys.buses {
            if !b.bridges.is_empty() {
                return Err(GenError::new(format!(
                    "bus `{}`: bridges are not generated yet",
                    b.name
                )));
            }
            let decodes = self
                .bus(b.bus)?
                .transactions
                .iter()
                .any(|t| t.params.iter().any(|(n, _)| n == "addr"));
            if decodes && b.slaves.iter().filter(|(_, r)| r.is_empty()).count() > 1 {
                return Err(GenError::new(format!(
                    "bus `{}` has several slaves without address ranges",
                    b.name
                )));
            }
        }
        let cpu = &insts[proc_idx];
        let cpu_name = ident(&cpu.name);
        // An emulator's direct memory bypasses the processor model's
        // handlers: what they do to the istream space's addresses comes from
        // its `on <space>.address` hook. Its key (the input wires it reads,
        // packed) and the output ports that drive them: a change of one
        // counts as a code write (`sig.addr_gen`).
        let addr_hook = match (prof.is_some_and(|p| p.direct_memory), self.isa.istream.as_ref()) {
            (true, Some(ist)) => self.addr_hook(cpu.comp, ist.space)?,
            _ => None,
        };
        let mut addr_key = String::new();
        let mut addr_drivers: Vec<(u32, u32)> = Vec::new();
        if let Some(wires) = &addr_hook {
            let mut at = 0u32;
            for &pi in wires {
                let (PortKind::In(t) | PortKind::AsyncIn(t)) = &cpu.comp.ports[pi as usize].kind else { continue };
                let w = match t {
                    Ty::Bool => 1,
                    Ty::UInt(n) => *n,
                    _ => return Err(GenError::new(format!("`on .address` of `{}` reads `{}`: only bool and uN wires make a key", cpu.comp.name, cpu.comp.ports[pi as usize].name))),
                };
                let v = match sys.wires.iter().find(|w| w.target == (proc_idx as u32, pi)).map(|w| &w.source) {
                    Some(hir::WireSource::Port((si, sp))) => {
                        addr_drivers.push((*si, *sp));
                        format!("self.sig.w_{}_{}", ident(&insts[*si as usize].name), ident(&insts[*si as usize].comp.ports[*sp as usize].name))
                    }
                    Some(hir::WireSource::Const(v)) => format!("{v}u128"),
                    None => "0u8".to_string(),
                };
                let _ = write!(addr_key, " | (({v}) as u64) << {at}");
                at += w;
            }
            if at > 64 {
                return Err(GenError::new(format!("`on .address` of `{}` reads more than 64 bits of wires", cpu.comp.name)));
            }
        }
        // A processor model with `on retire` owns its timing (SPEC 11.2c):
        // its own transactions are charged only their wait states.
        let cpu_retire = cpu
            .model
            .handlers
            .iter()
            .any(|h| h.kind == HandlerKind::Retire);
        let cpu_clock = match cpu.sys.clocks.first() {
            Some((_, c)) => *c,
            None => {
                return Err(GenError::new(format!(
                    "the processor `{}` needs a clock (`component {}: {} @ <clock>;`): a halted processor waits in cycles of it",
                    cpu.name, cpu.name, cpu.comp.name
                )))
            }
        };
        let isa_name = ident(&self.isa.name);

        // Component models, once per component.
        let mut done: Vec<DefId> = Vec::new();
        for i in &insts {
            if !done.contains(&i.comp.def) {
                done.push(i.comp.def);
                self.emit_component(i.comp)?;
            }
        }

        let mut o = String::new();
        let _ = write!(
            o,
            "\n/// The system `{}`.\npub mod system {{\n    use super::*;\n\n    /// How many of a clock's ticks (its period `p / q` time units) the\n    /// `d` units since it was last caught up hold, with `rem` (the part of\n    /// a tick, in `1 / q` units, that was left then); `rem` is what is left\n    /// now. Exact: a tick falls where it does in the finest unit all the\n    /// system's clocks share.\n    #[inline(always)]\n    pub fn ticks_in(d: clock::Time, (p, q): (u64, u64), rem: &mut u64) -> u64 {{\n        if d <= u32::MAX as u64 {{\n            let x = d * q + *rem;\n            *rem = x % p;\n            x / p\n        }} else {{\n            let x = d as u128 * q as u128 + *rem as u128;\n            *rem = (x % p as u128) as u64;\n            (x / p as u128).min(u64::MAX as u128) as u64\n        }}\n    }}\n\n    /// The time units until `r` more of the clock's ticks have passed.\n    #[inline(always)]\n    pub fn ticks_due(r: u32, (p, q): (u64, u64), rem: u64) -> clock::Time {{\n        ((r as u64).saturating_mul(p) - rem.min((r as u64).saturating_mul(p))).div_ceil(q)\n    }}\n\n    /// The time unit is `BASE_NUM / BASE_DEN` seconds.\n    pub const BASE_NUM: u128 = {};\n    pub const BASE_DEN: u128 = {};\n    /// The profile this crate was built with, its core, and whether the\n    /// processor reaches memory directly (`memory: direct`: approximate\n    /// time).\n    pub const PROFILE: &str = {:?};\n    pub const CORE: &str = {:?};\n    pub const DIRECT_MEMORY: bool = {};\n    /// Core-exact (SPEC 12, \"Fidelity\"): no concession beyond the\n    /// profile's memory, so time and device order as the decode core keeps\n    /// them (any of `sync: run`, `sync: quantum`, `events: block`,\n    /// `timing: approximate`, `devices: lazy` makes it false). With\n    /// `memory: direct` that is `emulate`'s behaviour, not `reference`'s.\n    pub const CORE_EXACT: bool = {};\n    /// Clock periods in time units.\n    pub mod clock {{\n        /// A time: a count of the system's time unit, the longest of\n        /// which the clocks that move time (the processor's, the buses')\n        /// are whole numbers. A device's own clock is a ratio of it (`R`).\n        pub type Time = u64;\n",
            sys.name,
            self.time_unit.0,
            self.time_unit.1,
            profile.unwrap_or("default"),
            if self.jit { "jit" } else if self.trace.is_some() { "trace" } else { "decode" },
            prof.is_some_and(|p| p.direct_memory),
            !(self.sync_run || self.timing_approx || self.sync_quantum.is_some() || self.sync_block || self.events_block || self.repeat_bulk != 0 || self.devices_lazy)
        );
        for (i, c) in sys.clocks.iter().enumerate() {
            let (n, d) = self.time_periods[i];
            // (`C`: a period that is whole, of a clock that may move time;
            // `R`: any clock's, as a ratio.)
            if d == 1 {
                let _ = writeln!(o, "        /// `{}`: {} / {} Hz\n        pub const C{i}: Time = {n};", c.name, c.hz_num, c.hz_den);
            }
            let _ = writeln!(o, "        /// `{}`: {} / {} Hz, its period `.0 / .1` units\n        pub const R{i}: (u64, u64) = ({n}, {d});", c.name, c.hz_num, c.hz_den);
        }
        o.push_str("    }\n");

        // Signals: one level array per bus instance and signal.
        let mut sig_fields = String::new();
        let mut sig_init = String::new();
        let mut events = String::new();
        // (bus index, signal def) -> (field, len, param type)
        let mut sig_names: Vec<(usize, DefId, String, Option<String>)> = Vec::new();
        for (bi, b) in sys.buses.iter().enumerate() {
            let info = self.bus(b.bus)?;
            for s in &info.signals {
                let (n, pty) = signal_lines(self, s)?;
                let f = format!("{}_{}", ident(&b.name), ident(&s.name));
                let _ = writeln!(sig_fields, "        pub {f}: [bool; {n}],");
                let _ = writeln!(sig_init, "                {f}: [false; {n}],");
                let _ = writeln!(events, "        {f}(usize, bool),");
                sig_names.push((bi, s.def, f, pty));
            }
        }
        // Wires: one level per output port; an edge when it changes.
        for i in &insts {
            for p in &i.comp.ports {
                if let PortKind::Out(t) = &p.kind {
                    let f = format!("w_{}_{}", ident(&i.name), ident(&p.name));
                    let _ = writeln!(sig_fields, "        pub {f}: {},", self.rty(t)?);
                    let _ = writeln!(sig_init, "                {f}: {},", self.default_value(t)?);
                    let _ = writeln!(events, "        {f},");
                }
            }
        }
        let _ = write!(
            o,
            "    #[allow(non_camel_case_types)]\n    #[derive(Clone, Copy, Debug, PartialEq)]\n    pub enum Event {{\n{events}    }}\n    /// Time and signal levels.\n    #[derive(Clone, Debug)]\n    pub struct Signals {{\n        /// Time in units of `BASE_NUM / BASE_DEN` seconds.\n        pub now: clock::Time,\n{sig_fields}        /// Edges not yet delivered, and whether there are any (for compiled\n        /// code, which cannot look into the queue).\n        pub events: Vec<Event>,\n        pub pending: bool,\n        /// Changes of the wires the processor's address hook reads (its\n        /// key, `<space>_addr_key`): counted with code memory's writes, so\n        /// that what checks those sees them.\n        pub addr_gen: u64,\n        /// The mask the address hook makes (`<space>_addr_mask`) as of\n        /// `addr_gen` = `gate_seen`; 0 until it is worked out (a change of\n        /// a wire it reads zeroes it), or when the hook is not a mask.\n        pub gate_seen: u64,\n        pub gate_mask: u64,\n    }}\n    impl Signals {{\n        pub fn new() -> Signals {{\n            Signals {{\n                now: 0,\n{sig_init}                events: Vec::new(),\n                pending: false,\n                addr_gen: 0,\n                gate_seen: u64::MAX,\n                gate_mask: 0,\n            }}\n        }}\n    }}\n"
        );

        // A saved state holds the time and the wires' levels (SPEC 12.2).
        // (Edges are delivered before a save; the address mask is worked
        // out again.)
        let pub_names = |text: &str| -> Vec<String> {
            text.lines().filter_map(|l| l.trim().strip_prefix("pub ")).filter_map(|l| l.split(':').next()).map(|n| n.to_string()).collect()
        };
        let mut saved_signals = vec!["now".to_string()];
        saved_signals.extend(pub_names(&sig_fields));
        o.push_str(&Self::save_impl("Signals", &saved_signals).replace("\n", "\n    ").replacen("impl", "    impl", 1).trim_end_matches(' ').to_string());
        // Tick marks: the last time each device's clock was caught up to.
        let mut marks = String::new();
        // (inst, handler clock port, system clock)
        let mut ticks: Vec<(usize, Option<u32>, u32)> = Vec::new();
        // Tick handlers that return their next deadline.
        let mut scheduled: Vec<(usize, Option<u32>)> = Vec::new();
        for (ii, i) in insts.iter().enumerate() {
            for h in &i.model.handlers {
                let HandlerKind::Tick { clock } = h.kind else {
                    continue;
                };
                let bound = i
                    .sys
                    .clocks
                    .iter()
                    .find(|(p, _)| {
                        *p == clock || (clock.is_some() && p.is_none() && i.sys.clocks.len() == 1)
                    })
                    .map(|(_, c)| *c)
                    .ok_or_else(|| {
                        GenError::new(format!(
                            "`{}`: its tick clock is not bound in the system",
                            i.name
                        ))
                    })?;
                let _ = writeln!(
                    marks,
                    "        /// When `{0}`'s clock was last caught up, and what part of a\n        /// tick was left then (in the clock's ratio's `1 / q` units).\n        pub {1}_{2}: clock::Time,\n        pub rem_{1}_{2}: u64,",
                    i.name,
                    ident(&i.name),
                    method_tick(i.comp, clock)
                );
                if h.ret == Ty::UInt(32) {
                    let _ = writeln!(
                        marks,
                        "        /// When `{}`'s `{}` must next run.\n        pub due_{}_{}: clock::Time,",
                        i.name,
                        method_tick(i.comp, clock),
                        ident(&i.name),
                        method_tick(i.comp, clock)
                    );
                    scheduled.push((ii, clock));
                }
                ticks.push((ii, clock, bound));
            }
        }
        let _ = write!(
            o,
            "    #[derive(Clone, Debug, Default)]\n    pub struct Marks {{\n{marks}        /// No device is due before this (at most the least `due_`):\n        /// `sync` has nothing to do until then.\n        pub next_due: clock::Time,\n    }}\n"
        );

        // (The marks whole: when each device was last caught up, and when
        // it is next due.)
        o.push_str(&Self::save_impl("Marks", &pub_names(&marks)).replace("\n", "\n    ").replacen("impl", "    impl", 1).trim_end_matches(' ').to_string());
        // Who masters a bus: the processor, and at most one device.
        // Only a bus with transactions has anything to initiate: the
        // first role of a signals-only bus (an interrupt controller on its
        // request lines) is not a master in this sense.
        let mut has_txns = Vec::new();
        for b in &sys.buses {
            has_txns.push(!self.bus(b.bus)?.transactions.is_empty());
        }
        let masters_any = |ii: usize| -> bool {
            sys.buses
                .iter()
                .zip(&has_txns)
                .any(|(b, t)| *t && b.masters.iter().any(|(i, _)| *i as usize == ii))
        };
        let dev_masters: Vec<usize> = (0..insts.len())
            .filter(|&ii| ii != proc_idx && masters_any(ii))
            .collect();
        // What a master can reach: the devices on the buses it masters, and
        // through any of them that master buses themselves (a bridge), the
        // devices on those, never itself or the processor. Its context
        // holds those, each `None` when the context is built inside another
        // one that cannot lend it (a cycle through the bridge).
        let mut reach: Vec<Vec<usize>> = vec![Vec::new(); insts.len()];
        for (ii, out) in reach.iter_mut().enumerate() {
            if ii != proc_idx && !dev_masters.contains(&ii) {
                continue;
            }
            let mut todo = vec![ii];
            let mut seen = vec![ii];
            while let Some(m) = todo.pop() {
                for (b, t) in sys.buses.iter().zip(&has_txns) {
                    if !*t || !b.masters.iter().any(|(i, _)| *i as usize == m) {
                        continue;
                    }
                    for ((si, _), _) in &b.slaves {
                        let si = *si as usize;
                        if si == proc_idx || seen.contains(&si) {
                            continue;
                        }
                        seen.push(si);
                        out.push(si);
                        if dev_masters.contains(&si) {
                            todo.push(si);
                        }
                    }
                }
            }
            out.sort();
        }
        if ticks.iter().any(|t| t.0 == proc_idx) {
            return Err(GenError::new(
                "an `on tick` handler on the processor model is not generated yet",
            ));
        }
        // A master's context holds every other device, so its bus calls can
        // reach them; any other device's context holds only the signals.
        let full = |ii: usize| ii == proc_idx || dev_masters.contains(&ii);
        let field = |src: &str, deref: bool, f: &str| -> String {
            if deref {
                format!("&mut *{src}.{f}")
            } else {
                format!("&mut {src}.{f}")
            }
        };
        // The context for `ii`, built from `src`: the board (`from` None,
        // owning every device) or the context of master `from`.
        let ctx_for = |ii: usize, src: &str, from: Option<usize>| -> String {
            let n = ident(&insts[ii].name);
            let deref = from.is_some();
            if full(ii) {
                let mut s = format!(
                    "Ctx_{n} {{ sig: {}, marks: {}",
                    field(src, deref, "sig"),
                    field(src, deref, "marks")
                );
                for &jj in &reach[ii] {
                    let jn = ident(&insts[jj].name);
                    let v = match from {
                        None => format!("Some(&mut {src}.{jn})"),
                        Some(x) if reach[x].contains(&jj) => format!("{src}.{jn}.as_deref_mut()"),
                        Some(_) => "None".to_string(),
                    };
                    let _ = write!(s, ", {jn}: {v}");
                }
                s.push_str(" }");
                s
            } else {
                format!("Ctx_{n} {{ sig: {} }}", field(src, deref, "sig"))
            }
        };
        let ticking = |ii: usize| ticks.iter().any(|t| t.0 == ii);
        // Statements that make device `ii` due (its scheduled ticks run at
        // the next sync), from a source holding the marks.
        let make_due = |ii: usize, src: &str, deref: bool| -> String {
            let n = ident(&insts[ii].name);
            let m = if deref {
                format!("(*{src}.marks)")
            } else {
                format!("{src}.marks")
            };
            scheduled
                .iter()
                .filter(|(i, _)| *i == ii)
                .map(|(_, clock)| {
                    format!(" {m}.due_{n}_{} = 0; {m}.next_due = 0;", method_tick(insts[ii].comp, *clock))
                })
                .collect()
        };
        // Statements that catch device `ii` up, from the board.
        let catch_from = |ii: usize, src: &str, _deref: bool| -> String {
            if !ticking(ii) {
                return String::new();
            }
            let n = ident(&insts[ii].name);
            if full(ii) {
                format!(
                    "{{ let mut c = {}; catch_up_{n}(&mut {src}.{n}, &mut c); }} ",
                    ctx_for(ii, src, None)
                )
            } else {
                format!("catch_up_{n}(&mut {src}.{n}, &mut {src}.sig, &mut {src}.marks); ")
            }
        };
        // The same inside master `from`'s context, for a device bound to `dev`.
        // A master whose reach that context cannot lend entirely (it is
        // inside a bridge the master's transfers would cross) is not caught
        // up here: it was before the bridge was entered, and is again after
        // the instruction.
        let catch_in = |ii: usize, from: usize| -> String {
            if !ticking(ii) {
                return String::new();
            }
            let n = ident(&insts[ii].name);
            if full(ii)
                && reach[ii]
                    .iter()
                    .any(|j| *j == from || !reach[from].contains(j))
            {
                return String::new();
            }
            if full(ii) {
                format!(
                    "{{ let mut c = {}; catch_up_{n}(dev, &mut c); }} ",
                    ctx_for(ii, "self", Some(from))
                )
            } else {
                // `devices: lazy(<time>)`: a device caught up less than so
                // long ago is not caught up again before a transaction.
                match (self.devices_behind, ticks.iter().find(|t| t.0 == ii)) {
                    (t, Some(tk)) if t > 0 => format!("if self.sig.now.wrapping_sub(self.marks.{n}_{}) >= {t} {{ catch_up_{n}(dev, &mut *self.sig, &mut *self.marks); }} ", method_tick(insts[ii].comp, tk.1)),
                    _ => format!("catch_up_{n}(dev, &mut *self.sig, &mut *self.marks); "),
                }
            }
        };
        // The bus a port is attached to.
        let attached = |ii: usize, pi: usize| -> Option<usize> {
            let ip = (ii as u32, pi as u32);
            sys.buses
                .iter()
                .position(|b| b.masters.contains(&ip) || b.slaves.iter().any(|(s, _)| *s == ip))
        };

        // Signal methods for an instance: emit through its ports, and read
        // the levels of the signals on its buses.
        let signal_methods = |g: &Gen<'a>, ii: usize| -> R<String> {
            let i = &insts[ii];
            let mut s = String::new();
            for (pi, p) in i.comp.ports.iter().enumerate() {
                let PortKind::Bus { bus, role } = p.kind else {
                    continue;
                };
                let info = g.bus(bus)?;
                let at = attached(ii, pi);
                let line = |sg: &hir::SignalInfo| -> (String, String) {
                    let idx = match sg.params.first() {
                        Some((n, _)) => format!("{} as usize", ident(n)),
                        None => "0".into(),
                    };
                    let f = at
                        .and_then(|bi| {
                            sig_names
                                .iter()
                                .find(|(b, d, _, _)| *b == bi && *d == sg.def)
                                .map(|x| x.2.clone())
                        })
                        .unwrap_or_default();
                    (f, idx)
                };
                for sg in Self::drivable(info, role) {
                    let mut ps = g.params_text(&sg.params)?;
                    if !ps.is_empty() {
                        ps.push_str(", ");
                    }
                    let (f, idx) = line(sg);
                    let body = if at.is_none() {
                        String::new()
                    } else {
                        format!("let i = {idx}; if self.sig.{f}[i] != value {{ self.sig.{f}[i] = value; self.sig.events.push(Event::{f}(i, value)); self.sig.pending = true; }}")
                    };
                    let _ = writeln!(
                        s,
                        "        fn emit_{}_{}(&mut self, {ps}value: bool) {{ {body} }}",
                        ident(&p.name),
                        ident(&sg.name)
                    );
                }
                for sg in &info.signals {
                    let (f, idx) = line(sg);
                    let body = if at.is_none() {
                        "false".to_string()
                    } else {
                        format!("self.sig.{f}[{idx}]")
                    };
                    let _ = writeln!(
                        s,
                        "        fn level_{}_{}(&mut self, {}) -> bool {{ {body} }}",
                        ident(&p.name),
                        ident(&sg.name),
                        g.params_text(&sg.params)?
                    );
                }
            }
            Ok(s)
        };

        // Flattening: a bridge's context again for each device on a bus it
        // masters that is no master itself, holding that device alone, so
        // the bridge's handlers compiled for it (they are generic over their
        // context) go straight to the device: the bridge partially
        // evaluated, by the compiler, for the device. A call into the bridge
        // gets it where its space and address are in a range the generator
        // proved (`flat_calls`) keeps every bus call the handler makes to
        // the device, in its ranges (the decode would choose it). Where the
        // proof does not settle, the bridge's own context, as before.
        // (`MACHINE_GEN_NOFLAT`: none.)
        struct FlatV {
            name: String,
            bus: usize,
            slave: hir::InstPort,
            /// Proved: (the bridge's handler: port, transaction), the space,
            /// and the address interval.
            sel: Vec<(u32, DefId, Option<i128>, i128, i128)>,
            /// The devices it holds (besides the signals and marks).
            devs: Vec<usize>,
            /// The processor's: the bridge's variant it calls the bridge
            /// with (by index), when the processor's own access is proved
            /// to reach it (`cpu_sel`).
            inner: Option<usize>,
        }
        let overlap = |a: &hir::AddressRange, b: &hir::AddressRange| -> bool {
            (a.space.is_none() || b.space.is_none() || a.space == b.space) && a.lo <= b.hi && b.lo <= a.hi
        };
        let mut flat: Vec<Vec<FlatV>> = (0..insts.len()).map(|_| Vec::new()).collect();
        if std::env::var_os("MACHINE_GEN_NOFLAT").is_none() {
            for (ii, vs) in flat.iter_mut().enumerate() {
                let i = &insts[ii];
                if ii == proc_idx || !full(ii) {
                    continue;
                }
                for (bi, b) in sys.buses.iter().enumerate() {
                    let Some(&(_, pm)) = b.masters.iter().find(|(m, _)| *m as usize == ii) else {
                        continue;
                    };
                    if !has_txns[bi] {
                        continue;
                    }
                    let info = self.bus(b.bus)?;
                    let order: Vec<&(hir::InstPort, Vec<hir::AddressRange>)> = b
                        .slaves
                        .iter()
                        .filter(|((s, _), r)| !r.is_empty() && *s as usize != ii)
                        .collect();
                    for (k, ((si, sp), ranges)) in order.iter().enumerate() {
                        let dev = &insts[*si as usize];
                        let answers = dev.model.handlers.iter().any(|h| matches!(h.kind, HandlerKind::Transaction { port, .. } if port == *sp));
                        let passes = order[..k].iter().any(|(_, rs)| rs.iter().any(|a| ranges.iter().any(|r| overlap(a, r))));
                        if !answers || passes || full(*si as usize) {
                            continue;
                        }
                        // Whether the calls a handler makes all go to the
                        // device, in its ranges.
                        let to_dev = |calls: &[(u32, DefId, Vec<Option<(i128, i128)>>)]| -> bool {
                            calls.iter().all(|(port, td, args)| {
                                let Some(t) = info.transactions.iter().find(|t| t.def == *td) else { return false };
                                if *port != pm {
                                    return false;
                                }
                                let at = |n: &str| t.params.iter().position(|(x, _)| x == n);
                                match at("addr") {
                                    Some(ak) => {
                                        let Some(Some((lo, hi))) = args.get(ak) else { return false };
                                        let sv = match at("space") {
                                            Some(sk) => match args.get(sk) {
                                                Some(Some((a, b))) if a == b => Some(*a),
                                                _ => return false,
                                            },
                                            None => None,
                                        };
                                        ranges.iter().any(|r| (r.space.is_none() || r.space == sv) && *lo >= r.lo as i128 && *hi <= r.hi as i128)
                                    }
                                    // Offered to every responder: none other
                                    // may answer it.
                                    None => !b.slaves.iter().any(|((s, p), _)| {
                                        (*s, *p) != (*si, *sp)
                                            && *s as usize != ii
                                            && insts[*s as usize].model.handlers.iter().any(|h| matches!(h.kind, HandlerKind::Transaction { port, transaction } if port == *p && transaction == *td))
                                    }),
                                }
                            })
                        };
                        let mut sel = Vec::new();
                        for h in &i.model.handlers {
                            let HandlerKind::Transaction { port: hp, transaction: td } = h.kind else { continue };
                            let PortKind::Bus { bus: hb, .. } = i.comp.ports[hp as usize].kind else { continue };
                            let Some(ht) = self.bus(hb)?.transactions.iter().find(|t| t.def == td) else { continue };
                            let at = |n: &str| ht.params.iter().position(|(x, _)| x == n);
                            let Some(ak) = at("addr") else { continue };
                            for r in ranges.iter() {
                                let mut known = Vec::new();
                                match (r.space, at("space")) {
                                    (Some(v), Some(sk)) => known.push((sk, (v, v))),
                                    (Some(_), None) => continue,
                                    _ => {}
                                }
                                for shrink in [0i128, 1, 3, 7] {
                                    let (lo, hi) = (r.lo as i128, r.hi as i128 - shrink);
                                    if hi < lo {
                                        break;
                                    }
                                    let mut kn = known.clone();
                                    kn.push((ak, (lo, hi)));
                                    if self.flat_calls(i.model, h, &kn).is_some_and(|c| !c.is_empty() && to_dev(&c)) {
                                        sel.push((hp, td, r.space, lo, hi));
                                        break;
                                    }
                                }
                            }
                        }
                        if sel.is_empty() {
                            continue;
                        }
                        vs.push(FlatV {
                            name: format!(
                                "Flat_{}_{}_{}",
                                ident(&i.name),
                                ident(&dev.name),
                                ident(&dev.comp.ports[*sp as usize].name)
                            ),
                            bus: bi,
                            slave: (*si, *sp),
                            sel,
                            devs: vec![*si as usize],
                            inner: None,
                        });
                    }
                }
            }
        }

        // Flattening at the processor: its own context again for each such
        // variant of a bridge on the bus it masters, holding the bridge and
        // the device, its decode the bridge alone, which it calls with the
        // variant: the board uses it for a space access whose handler the
        // generator proved (as above) makes only transactions the bridge
        // takes (no other device's range) and the variant was proved for,
        // while the masters the bridge would catch up first are not due.
        // (bits, write, space, the address interval, the variant, the guard)
        let mut cpu_sel: Vec<(DefId, u32, bool, i128, i128, usize, String)> = Vec::new();
        let mut cpu_flat: Vec<FlatV> = Vec::new();
        if std::env::var_os("MACHINE_GEN_NOFLAT").is_none() {
            let cpu_model = insts[proc_idx].model;
            for (bi, b) in sys.buses.iter().enumerate() {
                let Some(&(_, pm)) = b.masters.iter().find(|(m, _)| *m as usize == proc_idx) else { continue };
                if !has_txns[bi] {
                    continue;
                }
                let info = self.bus(b.bus)?;
                for ((si, sp), branges) in &b.slaves {
                    let si_ = *si as usize;
                    if si_ == proc_idx || flat[si_].is_empty() {
                        continue;
                    }
                    let others: Vec<&hir::AddressRange> = b.slaves.iter().filter(|((s, _), _)| *s != *si).flat_map(|(_, r)| r.iter()).collect();
                    // The masters the bridge's arm catches up first: when
                    // each is not due (scheduled), nothing is.
                    let mut guard = String::new();
                    let mut ok = true;
                    for &m in &reach[si_] {
                        if m != proc_idx && full(m) && ticking(m) && reach[proc_idx].contains(&m) && !catch_in(m, proc_idx).is_empty() {
                            let mn = ident(&insts[m].name);
                            for t in ticks.iter().filter(|t| t.0 == m) {
                                if !scheduled.contains(&(m, t.1)) {
                                    ok = false;
                                }
                                let _ = write!(guard, " && self.sig.now < self.marks.due_{mn}_{}", method_tick(insts[m].comp, t.1));
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    for (k, v) in flat[si_].iter().enumerate() {
                        let mut sel = Vec::new();
                        for h in &cpu_model.handlers {
                            let (space, bits, write) = match h.kind {
                                HandlerKind::SpaceRead { space, bits } => (space, bits, false),
                                HandlerKind::SpaceWrite { space, bits } => (space, bits, true),
                                _ => continue,
                            };
                            // (The device's own ranges first, then those the
                            // variant was proved for.)
                            let own = sys.buses[v.bus].slaves.iter().find(|(x, _)| *x == v.slave).map(|(_, r)| r.clone()).unwrap_or_default();
                            let mut cands: Vec<(i128, i128)> = own.iter().map(|r| (r.lo as i128, r.hi as i128)).collect();
                            cands.extend(v.sel.iter().map(|x| (x.3, x.4)));
                            cands.sort();
                            cands.dedup();
                            let mut proved: Vec<(i128, i128)> = Vec::new();
                            for (lo, hi) in cands {
                                if proved.iter().any(|p| p.0 <= lo && hi <= p.1) {
                                    continue;
                                }
                                for shrink in [0i128, 1, 3, 7] {
                                    if hi - shrink < lo {
                                        break;
                                    }
                                    let Some(calls) = self.flat_calls(cpu_model, h, &[(0, (lo, hi - shrink))]) else { break };
                                    let good = !calls.is_empty() && calls.iter().all(|(port, td, args)| {
                                        if *port != pm {
                                            return false;
                                        }
                                        let Some(t) = info.transactions.iter().find(|t| t.def == *td) else { return false };
                                        let at = |n: &str| t.params.iter().position(|(x, _)| x == n);
                                        let Some(ak) = at("addr") else { return false };
                                        let Some(Some((a0, a1))) = args.get(ak) else { return false };
                                        let sv = match at("space") {
                                            Some(sk) => match args.get(sk) {
                                                Some(Some((x, y))) if x == y => Some(*x),
                                                _ => return false,
                                            },
                                            None => None,
                                        };
                                        // The bridge takes it (no other device's
                                        // range, its own if it has any), and the
                                        // variant was proved for it.
                                        let theirs = others.iter().any(|r| (r.space.is_none() || sv.is_none() || r.space == sv) && *a0 <= r.hi as i128 && r.lo as i128 <= *a1);
                                        let mine = branges.is_empty() || branges.iter().any(|r| (r.space.is_none() || r.space == sv) && *a0 >= r.lo as i128 && *a1 <= r.hi as i128);
                                        !theirs && mine && v.sel.iter().any(|x| x.0 == *sp && x.1 == *td && (x.2.is_none() || x.2 == sv) && *a0 >= x.3 && *a1 <= x.4)
                                    });
                                    if good {
                                        sel.push((space, bits, write, lo, hi - shrink));
                                        proved.push((lo, hi - shrink));
                                        break;
                                    }
                                }
                            }
                        }
                        if sel.is_empty() {
                            continue;
                        }
                        let vi = flat[proc_idx].len() + cpu_flat.len();
                        let mut devs = vec![si_];
                        devs.extend(v.devs.iter().copied());
                        let name = format!("FlatCpu_{}", v.name.trim_start_matches("Flat_"));
                        cpu_flat.push(FlatV { name, bus: bi, slave: (*si, *sp), sel: Vec::new(), devs, inner: Some(k) });
                        for (space, bits, write, lo, hi) in sel {
                            cpu_sel.push((space, bits, write, lo, hi, vi, guard.clone()));
                        }
                    }
                }
            }
        }

        flat[proc_idx].extend(cpu_flat);

        // One context per instance.
        for (ii, i) in insts.iter().enumerate() {
            let cname = ident(&i.comp.name);
            let n = ident(&i.name);
            let mut fields = String::from("        pub sig: &'a mut Signals,\n");
            if full(ii) {
                fields.push_str("        pub marks: &'a mut Marks,\n");
                for &jj in &reach[ii] {
                    let j = &insts[jj];
                    let _ = writeln!(
                        fields,
                        "        pub {}: Option<&'a mut {}>,",
                        ident(&j.name),
                        ident(&j.comp.name)
                    );
                }
            }
            // The context, then its flattened variants (above): the
            // signals, the marks and the one device.
            let all_fields = fields;
            for variant in std::iter::once(None).chain(flat[ii].iter().map(Some)) {
            let (sname, fields) = match variant {
                Some(v) => {
                    let mut f = String::from("        pub sig: &'a mut Signals,\n        pub marks: &'a mut Marks,\n");
                    for &d in &v.devs {
                        let _ = writeln!(f, "        pub {}: Option<&'a mut {}>,", ident(&insts[d].name), ident(&insts[d].comp.name));
                    }
                    (v.name.clone(), f)
                }
                None => (format!("Ctx_{n}"), all_fields.clone()),
            };
            let mut m = String::new();
            for (pi, p) in i.comp.ports.iter().enumerate() {
                let PortKind::Bus { bus, role: 0 } = p.kind else {
                    continue;
                };
                let info = self.bus(bus)?;
                let inst_bi = sys
                    .buses
                    .iter()
                    .position(|b| b.masters.contains(&(ii as u32, pi as u32)));
                let inst_bus = inst_bi.map(|k| &sys.buses[k]);
                for tr in &info.transactions {
                    let ret_items: Vec<(Option<String>, Ty)> = match &tr.ret {
                        Some(Ty::Tuple(items)) => items.clone(),
                        _ => Vec::new(),
                    };
                    let ret = match &tr.ret {
                        Some(r) => self.rty(r)?,
                        None => "()".into(),
                    };
                    let open: R<Vec<String>> =
                        ret_items.iter().map(|(_, t)| self.open_value(t)).collect();
                    let open = if ret_items.is_empty() {
                        "()".to_string()
                    } else {
                        format!("({},)", open?.join(", "))
                    };
                    let mut body = String::new();
                    if let (Some(b), true) = (inst_bus, full(ii)) {
                        let base = tr.base_cycles.ok_or_else(|| {
                            GenError::new(format!(
                                "transaction `{}.{}`: the base cycle count cannot be derived (the initiating role's body is missing or not straight-line)",
                                info.name, tr.name
                            ))
                        })?;
                        let base = if ii == proc_idx && cpu_retire {
                            0
                        } else {
                            base
                        };
                        let period = format!("clock::C{}", b.clock);
                        let addr = tr
                            .params
                            .iter()
                            .find(|(n, _)| n == "addr")
                            .map(|(n, _)| ident(n));
                        let space = tr
                            .params
                            .iter()
                            .find(|(n, _)| n == "space")
                            .map(|(n, _)| ident(n));
                        let args: Vec<String> = tr.params.iter().map(|(n, _)| ident(n)).collect();
                        let n_ret = ret_items.len();
                        let pass: Vec<String> = (0..n_ret).map(|k| format!("r.{k}")).collect();
                        let result = if n_ret == 0 {
                            "()".to_string()
                        } else {
                            format!("({},)", pass.join(", "))
                        };
                        // Ranged slaves first, then the one without ranges;
                        // never the master's own ports.
                        let mut order: Vec<&(hir::InstPort, Vec<hir::AddressRange>)> =
                            b.slaves.iter().filter(|(_, r)| !r.is_empty()).collect();
                        order.extend(b.slaves.iter().filter(|(_, r)| r.is_empty()));
                        order.retain(|((si, _), _)| *si as usize != ii);
                        // A flattened variant: its device alone on its bus,
                        // nothing on the others (proved not reached).
                        if let Some(v) = variant {
                            if inst_bi == Some(v.bus) {
                                order.retain(|(s, _)| *s == v.slave);
                            } else {
                                order.clear();
                            }
                        }
                        for ((si, sp), ranges) in order {
                            let si = *si as usize;
                            let dev = &insts[si];
                            let dn = ident(&dev.name);
                            let handler = dev.model.handlers.iter().any(|h| matches!(h.kind, HandlerKind::Transaction { port, transaction } if port == *sp && transaction == tr.def));
                            // Entering a bridge: first catch up the masters behind
                            // it, while this context can still lend what their
                            // transfers reach.
                            let mut behind = String::new();
                            // (A variant's: the board's guard saw them not due.)
                            if full(si) && variant.is_none() {
                                for &m in &reach[si] {
                                    if m != ii && full(m) && ticking(m) && reach[ii].contains(&m) {
                                        let c = catch_in(m, ii);
                                        if !c.is_empty() {
                                            let mn = ident(&insts[m].name);
                                            // Only when it is due: by its own
                                            // deadline it does nothing before.
                                            let mine: Vec<&(usize, Option<u32>, u32)> = ticks.iter().filter(|t| t.0 == m).collect();
                                            let gate = if mine.iter().all(|t| scheduled.contains(&(m, t.1))) {
                                                let dues: Vec<String> = mine.iter().map(|t| format!("self.sig.now >= self.marks.due_{mn}_{}", method_tick(insts[m].comp, t.1))).collect();
                                                dues.join(" || ")
                                            } else {
                                                "true".to_string()
                                            };
                                            let _ = write!(behind, "if {gate} {{ if let Some(dev) = self.{mn}.as_deref_mut() {{ {c}}} }} ");
                                        }
                                    }
                                }
                            }
                            let catch = format!("{behind}let Some(dev) = self.{dn}.as_deref_mut() else {{ self.sig.now += {base} * {period}; return {open}; }}; {}", catch_in(si, ii));
                            // The responder may have changed what it schedules:
                            // it is due again after the access.
                            // Into the device with its context; into a bridge
                            // with flattened variants, with the one whose
                            // device the address is in (above).
                            let base_ctx = ctx_for(si, "self", Some(ii));
                            let ctx_call = |ctx: &str| {
                                format!(
                                    "{{ let mut c = {ctx}; dev.on_{}_{}(&mut c, {}) }}",
                                    ident(&dev.comp.ports[*sp as usize].name),
                                    ident(&tr.name),
                                    args.join(", ")
                                )
                            };
                            // (The variants proved for this handler, whose
                            // device this context can lend.)
                            let fv: Vec<(usize, &FlatV, Vec<(Option<i128>, i128, i128)>)> = flat[si]
                                .iter()
                                .enumerate()
                                .filter(|(_, v)| reach[ii].contains(&(v.slave.0 as usize)))
                                .map(|(k, v)| (k, v, v.sel.iter().filter(|x| x.0 == *sp && x.1 == tr.def).map(|x| (x.2, x.3, x.4)).collect::<Vec<_>>()))
                                .filter(|x| !x.2.is_empty())
                                .collect();
                            let inner = variant.and_then(|v| v.inner.filter(|_| v.slave.0 as usize == si));
                            let sel_call = match (&addr, fv.is_empty(), inner) {
                                (_, _, Some(k)) => {
                                    let v = &flat[si][k];
                                    let mut ctx = format!("{} {{ sig: &mut *self.sig, marks: &mut *self.marks", v.name);
                                    for &d in &v.devs {
                                        let hn = ident(&insts[d].name);
                                        let _ = write!(ctx, ", {hn}: self.{hn}.as_deref_mut()");
                                    }
                                    ctx.push_str(" }");
                                    ctx_call(&ctx)
                                }
                                (Some(a), false, None) => {
                                    let mut arms = String::new();
                                    for (k, v, _) in &fv {
                                        let hn = ident(&insts[v.slave.0 as usize].name);
                                        let ctx = format!("{} {{ sig: &mut *self.sig, marks: &mut *self.marks, {hn}: self.{hn}.as_deref_mut() }}", v.name);
                                        let _ = write!(arms, "{} => {}, ", k + 1, ctx_call(&ctx));
                                    }
                                    let in_ranges = |rs: &[(i128, i128)]| -> String {
                                        rs.iter()
                                            .map(|r| format!("(({a} as u128) >= {:#x} && ({a} as u128) <= {:#x})", r.0, r.1))
                                            .collect::<Vec<_>>()
                                            .join(" || ")
                                    };
                                    let chain = |space: Option<i128>| -> String {
                                        let mut s = String::new();
                                        for (k, _, sel) in &fv {
                                            let rs: Vec<(i128, i128)> = sel
                                                .iter()
                                                .filter(|r| r.0.is_none() || r.0 == space)
                                                .map(|r| (r.1, r.2))
                                                .collect();
                                            if !rs.is_empty() {
                                                let _ = write!(s, "if {} {{ {} }} else ", in_ranges(&rs), k + 1);
                                            }
                                        }
                                        s.push_str("{ 0 }");
                                        s
                                    };
                                    let mut spaces: Vec<i128> = fv.iter().flat_map(|x| x.2.iter().filter_map(|r| r.0)).collect();
                                    spaces.sort();
                                    spaces.dedup();
                                    let sel = match (&space, spaces.is_empty()) {
                                        (Some(s), false) => {
                                            let mut t = String::new();
                                            for v in &spaces {
                                                let _ = write!(t, "if {s} as i128 == {v} {{ {} }} else ", chain(Some(*v)));
                                            }
                                            t.push_str("{ 0 }");
                                            t
                                        }
                                        _ => chain(None),
                                    };
                                    format!("match {sel} {{ {arms}_ => {} }}", ctx_call(&base_ctx))
                                }
                                _ => ctx_call(&base_ctx),
                            };
                            // The responder may have changed what it schedules:
                            // it is due again after the access, unless its
                            // handler (in every space its ranges are in)
                            // writes nothing its ticks read: caught up, its
                            // deadline stands.
                            let still = match dev.model.handlers.iter().find(|h| matches!(h.kind, HandlerKind::Transaction { port, transaction } if port == *sp && transaction == tr.def)) {
                                Some(h) if ticking(si) && std::env::var_os("MACHINE_GEN_NOSTILL").is_none() => {
                                    let si_space = tr.params.iter().position(|(n, _)| n == "space").and_then(|k| h.params.get(k).copied());
                                    let mut vs: Vec<Option<i128>> = ranges.iter().map(|r| r.space).collect();
                                    vs.sort();
                                    vs.dedup();
                                    if vs.is_empty() {
                                        vs.push(None);
                                    }
                                    vs.iter().all(|v| self.writes_nothing_ticks_read(dev.model, h, match (v, si_space) {
                                        (Some(v), Some(l)) => Some((l, *v)),
                                        _ => None,
                                    }))
                                }
                                _ => false,
                            };
                            let due = if still { String::new() } else { make_due(si, "self", true) };
                            let call = format!("{{ let r = {sel_call};{due} r }}");
                            let Some(a) = addr.clone() else {
                                // Not decoded: offered to each responder that
                                // handles it, in binding order, until one
                                // does not decline.
                                if handler {
                                    let _ = writeln!(
                                        body,
                                        "        {{\n            {catch}if let Some(r) = {call} {{\n                self.sig.now += ({base} + r.{n_ret} as clock::Time) * {period};\n                return {result};\n            }}\n        }}"
                                    );
                                }
                                continue;
                            };
                            let cond = if ranges.is_empty() {
                                "true".to_string()
                            } else {
                                let parts: Vec<String> = ranges
                                    .iter()
                                    .map(|r| {
                                        let sp = match (r.space, &space) {
                                            (Some(v), Some(s)) => format!("{s} as i128 == {v} && "),
                                            _ => String::new(),
                                        };
                                        format!("({sp}({a} as u128) >= {:#x} && ({a} as u128) <= {:#x})", r.lo, r.hi)
                                    })
                                    .collect();
                                parts.join(" || ")
                            };
                            if !handler {
                                // Selected, but the device does not answer this transaction.
                                let _ = writeln!(body, "        if {cond} {{ self.sig.now += {base} * {period}; return {open}; }}");
                                continue;
                            }
                            // Lazy catch-up: in a space where the handler
                            // reads nothing the device's ticks write and writes
                            // nothing they read (and they reach no bus), the
                            // device is not caught up first, nor made due
                            // after: the ticks it skips come out the same.
                            // (`MACHINE_GEN_NOLAZY`: always caught up.)
                            let lazy_ranges: Vec<i128> = match (&space, dev.model.handlers.iter().find(|h| matches!(h.kind, HandlerKind::Transaction { port, transaction } if port == *sp && transaction == tr.def))) {
                                (Some(_), Some(h)) if ticking(si) && std::env::var_os("MACHINE_GEN_NOLAZY").is_none() => {
                                    let si_space = tr.params.iter().position(|(n, _)| n == "space").and_then(|k| h.params.get(k).copied());
                                    let mut vs: Vec<i128> = ranges.iter().filter_map(|r| r.space).collect();
                                    vs.sort();
                                    vs.dedup();
                                    vs.into_iter().filter(|v| si_space.is_some_and(|l| self.lazy_access(dev.model, h, Some((l, *v))))).collect()
                                }
                                _ => Vec::new(),
                            };
                            if !lazy_ranges.is_empty() {
                                let a = addr.clone().unwrap();
                                let s_ = space.clone().unwrap();
                                let lcond: Vec<String> = ranges
                                    .iter()
                                    .filter(|r| r.space.is_some_and(|v| lazy_ranges.contains(&v)))
                                    .map(|r| format!("({s_} as i128 == {} && ({a} as u128) >= {:#x} && ({a} as u128) <= {:#x})", r.space.unwrap(), r.lo, r.hi))
                                    .collect();
                                let lcall = &sel_call;
                                let _ = writeln!(
                                    body,
                                    "        if {} {{\n            {behind}let Some(dev) = self.{dn}.as_deref_mut() else {{ self.sig.now += {base} * {period}; return {open}; }};\n            match {lcall} {{\n                Some(r) => {{\n                    self.sig.now += ({base} + r.{n_ret} as clock::Time) * {period};\n                    return {result};\n                }}\n                None => {{\n                    self.sig.now += {base} * {period};\n                    return {open};\n                }}\n            }}\n        }}",
                                    lcond.join(" || ")
                                );
                            }
                            let _ = writeln!(
                                body,
                                "        if {cond} {{\n            {catch}match {call} {{\n                Some(r) => {{\n                    self.sig.now += ({base} + r.{n_ret} as clock::Time) * {period};\n                    return {result};\n                }}\n                None => {{\n                    self.sig.now += {base} * {period};\n                    return {open};\n                }}\n            }}\n        }}"
                            );
                        }
                        let _ = writeln!(body, "        self.sig.now += {base} * {period};");
                    }
                    // (A variant's: inlined into the bridge or processor
                    // compiled for it, so the chain is one function.)
                    let inl = if variant.is_some() { "        #[inline(always)]\n" } else { "" };
                    let _ = write!(
                        m,
                        "{inl}        fn {}_{}(&mut self, {}) -> {ret} {{\n{body}        {open}\n        }}\n",
                        ident(&p.name),
                        ident(&tr.name),
                        self.params_text(&tr.params)?
                    );
                }
            }
            m.push_str(&signal_methods(self, ii)?);
            // `port.clocks(n)`: this instance's clock periods in the bus's.
            if let Some((_, ic)) = i.sys.clocks.first() {
                for (pi, p) in i.comp.ports.iter().enumerate() {
                    if !matches!(p.kind, PortKind::Bus { .. }) {
                        continue;
                    }
                    if let Some(b) = attached(ii, pi) {
                        let _ = writeln!(
                            m,
                            "        fn clocks_{}(&mut self, n: u32) -> u32 {{ (n as clock::Time * clock::R{ic}.0).div_ceil(clock::R{ic}.1 * clock::C{}) as u32 }}",
                            ident(&p.name),
                            sys.buses[b].clock
                        );
                    }
                }
            }
            for (pi, p) in i.comp.ports.iter().enumerate() {
                let pn = ident(&p.name);
                match &p.kind {
                    PortKind::Out(t) => {
                        let f = format!("w_{n}_{pn}");
                        let rt = self.rty(t)?;
                        let _ = writeln!(
                            m,
                            "        fn read_{pn}(&mut self) -> {rt} {{ self.sig.{f} }}"
                        );
                        // (A wire the processor's address hook reads: its key
                        // changed, which counts as a code write.)
                        let gen = if addr_drivers.contains(&(ii as u32, pi as u32)) { " self.sig.addr_gen = self.sig.addr_gen.wrapping_add(1); self.sig.gate_mask = 0;" } else { "" };
                        let _ = writeln!(m, "        fn write_{pn}(&mut self, value: {rt}) {{ if self.sig.{f} != value {{ self.sig.{f} = value; self.sig.events.push(Event::{f}); self.sig.pending = true;{gen} }} }}");
                    }
                    PortKind::In(t) | PortKind::AsyncIn(t) => {
                        let rt = self.rty(t)?;
                        let src = sys
                            .wires
                            .iter()
                            .find(|w| w.target == (ii as u32, pi as u32))
                            .map(|w| &w.source);
                        let body = match src {
                            Some(hir::WireSource::Port((si, sp))) => {
                                format!(
                                    "self.sig.w_{}_{}",
                                    ident(&insts[*si as usize].name),
                                    ident(&insts[*si as usize].comp.ports[*sp as usize].name)
                                )
                            }
                            Some(hir::WireSource::Const(v)) => match t {
                                Ty::Bool => format!("{}", *v != 0),
                                _ => format!("{v} as {rt}"),
                            },
                            None => self.default_value(t)?,
                        };
                        let _ = writeln!(m, "        fn read_{pn}(&mut self) -> {rt} {{ {body} }}");
                    }
                    _ => {}
                }
            }
            // `steady(mask, n, clock)`: until when, by this instance's
            // clocks: a tick short (where in its tick the clock is, is not
            // looked at), and short by what the device may be behind
            // (`devices: lazy`).
            if !i.sys.clocks.is_empty() {
                let arms: String = i.sys.clocks.iter().enumerate().map(|(k, (_, ic))| format!("{k} => clock::R{ic}, ")).collect();
                let behind = self.devices_behind;
                let _ = writeln!(
                    m,
                    "        fn steady_asked(&mut self) -> bool {{ rt::steady::asked() }}\n        fn steady(&mut self, mask: u32, n: u64, clock: u32) {{ let p = match clock {{ {arms}_ => return }}; let t = ((n.max(1) - 1).min(1 << 40).saturating_mul(p.0) / p.1).saturating_sub({behind}); if t > 0 {{ rt::steady::say(mask, self.sig.now.saturating_add(t)); }} }}"
                );
            }
            let _ = write!(o, "    pub struct {sname}<'a> {{\n{fields}    }}\n    impl {cname}Ports for {sname}<'_> {{\n{m}    }}\n");
            }
        }

        // Catch-up functions: run a device's clocks up to the present.
        for (ii, i) in insts.iter().enumerate() {
            let mine: Vec<&(usize, Option<u32>, u32)> =
                ticks.iter().filter(|t| t.0 == ii).collect();
            if mine.is_empty() {
                continue;
            }
            let n = ident(&i.name);
            let cname = ident(&i.comp.name);
            let mut body = String::new();
            for (_, clock, sc) in mine {
                let mt = method_tick(i.comp, *clock);
                let sched = scheduled.contains(&(ii, *clock));
                let (call_pre, after) = if sched {
                    (
                        "let r = ",
                        format!("\n                {{m}}.due_{n}_{mt} = {{m}}.{n}_{mt}.saturating_add(ticks_due(r, p, {{m}}.rem_{n}_{mt}));\n                if {{m}}.due_{n}_{mt} < {{m}}.next_due {{{{ {{m}}.next_due = {{m}}.due_{n}_{mt}; }}}}"),
                    )
                } else {
                    ("", String::new())
                };
                if full(ii) {
                    let after = after.replace("{m}", "c.marks");
                    let _ = write!(
                        body,
                        "        {{\n            let p = clock::R{sc};\n            let mut k = ticks_in(c.sig.now - c.marks.{n}_{mt}, p, &mut c.marks.rem_{n}_{mt});\n            c.marks.{n}_{mt} = c.sig.now;\n            while k > 0 {{\n                let s = k.min(u32::MAX as u64);\n                k -= s;\n                {call_pre}dev.{mt}(&mut *c, s as u32);{after}\n            }}\n        }}\n"
                    );
                } else {
                    let after = after.replace("{m}", "marks");
                    let _ = write!(
                        body,
                        "        {{\n            let p = clock::R{sc};\n            let mut k = ticks_in(sig.now - marks.{n}_{mt}, p, &mut marks.rem_{n}_{mt});\n            marks.{n}_{mt} = sig.now;\n            while k > 0 {{\n                let s = k.min(u32::MAX as u64);\n                k -= s;\n                let mut c = Ctx_{n} {{ sig: &mut *sig }};\n                {call_pre}dev.{mt}(&mut c, s as u32);{after}\n            }}\n        }}\n"
                    );
                }
            }
            let sig = if full(ii) {
                format!("c: &mut Ctx_{n}<'_>")
            } else {
                "sig: &mut Signals, marks: &mut Marks".to_string()
            };
            let _ = write!(o, "    /// Run `{n}`'s clocks up to the present.\n    pub fn catch_up_{n}(dev: &mut {cname}, {sig}) {{\n{body}    }}\n");
        }
        let ctx_cpu = |b: &str| ctx_for(proc_idx, b, None);

        // The board.
        let mut fields = String::from("        pub sig: Signals,\n        pub marks: Marks,\n        /// The edges being delivered (`board_deliver`): the buffer is kept\n        /// from one delivery to the next.\n        pub delivering: Vec<Event>,\n        /// Time the current instruction spent fetching code (overlapped\n        /// with its execution at retire).\n        pub code_time: clock::Time,\n        /// The bus unit code was last fetched from directly (`memory: direct`).\n        pub direct_code: u64,\n");
        let mut init = String::from(
            "            sig: Signals::new(),\n            marks: Marks::default(),\n            delivering: Vec::new(),\n            code_time: 0,\n            direct_code: u64::MAX,\n",
        );
        for i in &insts {
            let _ = writeln!(
                fields,
                "        pub {}: {},",
                ident(&i.name),
                ident(&i.comp.name)
            );
            let _ = writeln!(
                init,
                "            {}: {}::new(),",
                ident(&i.name),
                ident(&i.comp.name)
            );
        }
        // Direct memory (`memory: direct`): the processor's accesses in the
        // ranges of slaves whose memory declares `direct` read and write
        // the cells, charged a transfer's clocks for each bus-width unit
        // they touch; code is charged once a unit, as a one-unit buffer.
        let mut direct = String::new();
        let mut direct_hooks = (String::new(), String::new(), String::new());
        // The processor's address hook in direct memory: the board's fns
        // (`cpu_addr`, `cpu_span`), the bus's (`<space>_addr_key`,
        // `<space>_addr_mask`), and the trace core's code pages through it.
        let mut gate_fns = String::new();
        let mut gate_bus = String::new();
        let mut gate_code: Option<String> = None;
        // The JIT core: the code-write counters' offsets in the board, the
        // direct memory's ranges, their pointers, and code hits.
        let mut jit_writes = String::new();
        let mut jit_mems = String::new();
        let mut jit_ptrs = String::new();
        let mut jit_hits = String::new();
        // The JIT core's kernels reach direct memory through the bus.
        let mut direct_fwd = String::new();
        if prof.is_some_and(|p| p.direct_memory) {
            if cpu_retire {
                return Err(GenError::new(format!(
                    "profile `{}`: `memory: direct` bypasses the processor model's accesses, but `{}` times instructions itself (`on retire`)",
                    prof.unwrap().name,
                    cpu.name
                )));
            }
            let msp = self.isa.istream.as_ref().map(|i| self.spaces[&i.space]);
            let mut reads = String::new();
            let mut writes = String::new();
            let mut peeks = String::new();
            let mut pokes = String::new();
            let mut costs = String::new();
            let mut fetches = String::new();
            // Kernels' blocks: the memory holding a span of addresses (its
            // number, by cells), and each memory's cells.
            let mut spans = String::new();
            let mut span_cells: Vec<String> = Vec::new();
            // The trace core: code pages of direct memories, their write
            // counts, and fetches charged without reading.
            let mut pages = String::new();
            let mut stamps = String::new();
            let mut freshes = String::new();
            let mut skips = String::new();
            let mut marks = String::new();
            let mut charges = String::new();
            let mut jit_times = String::new();
            let mut jit_units = String::new();
            let mut numbered: Vec<(usize, String)> = Vec::new();
            if let Some(msp) = msp.filter(|s| s.cell_bits == 8 && s.little_endian) {
                for b in sys.buses.iter().filter(|b| b.masters.iter().any(|(m, _)| *m as usize == proc_idx)) {
                    let info = self.bus(b.bus)?;
                    let tr = |name: &str| info.transactions.iter().find(|t| t.name == name);
                    let (Some(rd), Some(wr)) = (tr("read"), tr("write")) else { continue };
                    let (Some(rbase), Some(wbase)) = (rd.base_cycles, wr.base_cycles) else { continue };
                    let mut unit_bytes = 1u64;
                    if let Some(Ty::Tuple(items)) = &rd.ret {
                        if let Some((_, Ty::UInt(w))) = items.iter().find(|(n, _)| n.as_deref() == Some("data")) {
                            unit_bytes = (*w as u64 / 8).max(1);
                        }
                    }
                    // The `space` value that is the isa's memory space, by name.
                    let mem_value = rd.params.iter().find(|(n, _)| n == "space").and_then(|(_, t)| match t {
                        Ty::Enum(e) => self.enums[e].variants.iter().find(|(v, _)| v.eq_ignore_ascii_case(&msp.name)).map(|(_, x)| *x),
                        _ => None,
                    });
                    let period = format!("clock::C{}", b.clock);
                    for ((si, sp), ranges) in &b.slaves {
                        let dev = &insts[*si as usize];
                        let Some(m) = dev.model.mems.iter().find(|m| m.direct.as_ref().is_some_and(|d| d.port == *sp)) else { continue };
                        let d = m.direct.as_ref().unwrap();
                        let cells = format!("self.{}.{}", ident(&dev.name), ident(&m.name));
                        let index = |a: &str| if d.mask == u128::MAX { format!("({a}) as usize") } else { format!("(({a}) & {:#x}) as usize", d.mask) };
                        for r in ranges {
                            if let Some(v) = r.space {
                                if Some(v) != mem_value { continue; }
                            }
                            if d.mask == u128::MAX && r.hi >= m.len as u128 { continue; }
                            let cond = format!("addr >= {:#x} && last <= {:#x}", r.lo, r.hi);
                            let units = format!("(last / {unit_bytes} - addr / {unit_bytes} + 1) as clock::Time");
                            let _ = writeln!(reads, "        if {cond} {{ let mut v: u128 = 0; for i in 0..n {{ v |= ({cells}[{}] as u128) << (8 * i); }} self.sig.now += {units} * {} * {period}; return Some(v); }}", index("addr + i"), rbase as u128 + d.wait);
                            let _ = writeln!(peeks, "        if {cond} {{ let mut v: u128 = 0; for i in 0..n {{ v |= ({cells}[{}] as u128) << (8 * i); }} return Some(v); }}", index("addr + i"));
                            let _ = writeln!(costs, "        if !write && {cond} {{ return Some({units} * {} * {period}); }}", rbase as u128 + d.wait);
                            let stamp = if self.trace.is_some() {
                                format!(" let k = {}; if {cells}_code[k >> 12] & (1u32 << ((k >> 7) & 31)) != 0 {{ {} }}", index("addr + i"), crate::gen::code_hit(&cells, "k"))
                            } else {
                                String::new()
                            };
                            {
                                let k = match span_cells.iter().position(|c| *c == cells) {
                                    Some(k) => k,
                                    None => {
                                        span_cells.push(cells.clone());
                                        span_cells.len() - 1
                                    }
                                };
                                // A write's span holds no recorded code (a
                                // write there is more than a store).
                                let code = if self.trace.is_some() && !d.read_only {
                                    format!(" if write {{ for b in (o >> 7)..=(ol >> 7) {{ if {cells}_code[b >> 5] & (1u32 << (b & 31)) != 0 {{ return None; }} }} }}")
                                } else {
                                    String::new()
                                };
                                let writable = if d.read_only { "!write && " } else { "" };
                                let _ = writeln!(spans, "        if {writable}{cond} {{ let o = {}; let ol = {}; if ol != o + (len - 1) as usize {{ return None; }}{code} return Some(({k}, o)); }}", index("addr"), index("last"));
                            }
                            if !d.read_only {
                                let _ = writeln!(writes, "        if {cond} {{ for i in 0..n {{ {cells}[{}] = (value >> (8 * i)) as u8;{stamp} }} self.sig.now += {units} * {} * {period}; return true; }}", index("addr + i"), wbase as u128 + d.wait);
                                let _ = writeln!(pokes, "        if {cond} {{ for i in 0..n {{ {cells}[{}] = (value >> (8 * i)) as u8;{stamp} }} return true; }}", index("addr + i"));
                                let _ = writeln!(costs, "        if write && {cond} {{ return Some({units} * {} * {period}); }}", wbase as u128 + d.wait);
                            }
                            if self.trace.is_some() {
                                let k = match numbered.iter().position(|(_, c)| *c == cells) {
                                    Some(k) => k,
                                    None => {
                                        numbered.push((*si as usize, cells.clone()));
                                        let _ = writeln!(stamps, "            {} => {cells}_stamps.get((page & 0xFF_FFFF) as usize).copied().unwrap_or(0),", numbered.len() - 1);
                                        let _ = writeln!(freshes, "            {} => {{ let p = (page & 0xFF_FFFF) as usize; (0..32).all(|b| mask & (1u32 << b) == 0 || {cells}_hits.get(p * 32 + b).is_some_and(|h| h.wrapping_sub(stamp) as i32 <= 0)) }}", numbered.len() - 1);
                                        let _ = writeln!(marks, "            {} => {{ let p = (page & 0xFF_FFFF) as usize; if let Some(c) = {cells}_code.get_mut(p) {{ *c |= bits; let k0 = p * 4096 + (addr & 0xFFF) as usize; for k in k0..(k0 + n as usize).min((p + 1) * 4096) {{ if let Some(w) = {cells}_cbits.get_mut(k >> 6) {{ *w |= 1u64 << (k & 63); }} }} }} }}", numbered.len() - 1);
                                        let _ = writeln!(jit_times, "            {} => {{ let last = addr.wrapping_add(n as u64 - 1); Some((last / {unit_bytes} - addr / {unit_bytes} + 1) as clock::Time * {} * {period}) }}", numbered.len() - 1, rbase as u128 + d.wait);
                                        let _ = writeln!(jit_units, "            {} => {{ let last = addr.wrapping_add(n as u64 - 1); Some((addr / {unit_bytes}, last / {unit_bytes}, {} * {period})) }}", numbered.len() - 1, rbase as u128 + d.wait);
                                        let _ = writeln!(charges, "            {} => {{ let last = addr.wrapping_add(n as u64 - 1); let (u0, u1) = (addr / {unit_bytes}, last / {unit_bytes}); let c = u1 - u0 + 1 - (u0 == self.direct_code) as u64; self.direct_code = u1; let t = c as clock::Time * {} * {period}; self.sig.now += t; self.code_time += t; true }}", numbered.len() - 1, rbase as u128 + d.wait);
                                        numbered.len() - 1
                                    }
                                };
                                let _ = writeln!(pages, "        if addr >= {:#x} && addr <= {:#x} {{ return Some((({k} as u32) << 24) | ({} >> 12) as u32); }}", r.lo, r.hi, index("addr"));
                                // Four memories at most (eight pointers).
                                if k < 4 {
                                    let abits = match &msp.addr { Ty::UInt(b) => *b, _ => 64 };
                                    let am = if abits >= 64 { u64::MAX } else { (1u64 << abits) - 1 };
                                    let mk = if d.mask == u128::MAX { u64::MAX } else { d.mask as u64 };
                                    let write = if d.read_only { "None".to_string() } else { format!("Some({} * {period})", wbase as u128 + d.wait) };
                                    let _ = write!(jit_mems, "JitMem {{ amask: {am:#x}, lo: {:#x}, hi: {:#x}, mask: {mk:#x}, read: {} * {period}, write: {write}, unit: {unit_bytes}, cells: {}, code: Some({}), mem: {k} }}, ", r.lo, r.hi, rbase as u128 + d.wait, 2 * k, 2 * k + 1);
                                    if !jit_ptrs.contains(&format!("out[{}]", 2 * k)) {
                                        let _ = writeln!(jit_ptrs, "        out[{}] = {cells}.as_ptr() as usize as u64; out[{}] = {cells}_code.as_ptr() as usize as u64;", 2 * k, 2 * k + 1);
                                        let _ = writeln!(jit_hits, "            {k} => {{ {} }}", crate::gen::code_hit(&cells, "k"));
                                    }
                                }
                                let _ = writeln!(skips, "        if addr >= {:#x} && last <= {:#x} {{ let (u0, u1) = (addr / {unit_bytes}, last / {unit_bytes}); let c = u1 - u0 + 1 - (u0 == self.direct_code) as u64; self.direct_code = u1; let t = c as clock::Time * {} * {period}; self.sig.now += t; self.code_time += t; return true; }}", r.lo, r.hi, rbase as u128 + d.wait);
                            }
                            let _ = writeln!(fetches, "        if addr >= {:#x} && addr <= {:#x} {{ let u = addr / {unit_bytes}; if u != self.direct_code {{ self.direct_code = u; let t = {} * {period}; self.sig.now += t; self.code_time += t; }} return Some({cells}[{}]); }}", r.lo, r.hi, rbase as u128 + d.wait, index("addr"));
                        }
                    }
                }
                let abits = match &msp.addr { Ty::UInt(b) => *b, _ => 64 };
                let amask = mask_literal(abits, "u64");
                if addr_hook.is_some() {
                    // Through the processor's `on <space>.address` (the A20
                    // gate): an access whose bytes it keeps together, else
                    // the model's handlers, which apply it themselves.
                    let aty = native(abits, false).1;
                    let sn = ident(&msp.name);
                    let _ = write!(
                        gate_fns,
                        "        /// The processor's `on {sn}.address` itself (the bus's mask first).\n        #[inline]\n        pub fn cpu_hook(&mut self, a: u64) -> u64 {{\n            let mut ctx = {};\n            self.{cpu_name}.{sn}_address(&mut ctx, (a & {amask}) as {aty}) as u64\n        }}\n        /// The hook as the AND with a mask (`sig.gate_mask`; 0: it is not\n        /// one), worked out again when a wire it reads has changed\n        /// (`sig.addr_gen`): the AND it is on single bits and a few patterns.\n        #[cold]\n        #[inline(never)]\n        pub fn gate_mask(&mut self) -> u64 {{\n            if self.sig.gate_seen != self.sig.addr_gen {{\n                self.sig.gate_seen = self.sig.addr_gen;\n                let m = self.cpu_hook({amask});\n                let plain = self.cpu_hook(0) == 0\n                    && (0..{abits}).all(|i| {{ let b = 1u64 << i; self.cpu_hook(b) == b & m }})\n                    && [0x5555_5555_5555_5555u64, 0xAAAA_AAAA_AAAA_AAAA, 0x0F0F_0F0F_0F0F_0F0F].iter().all(|p| {{ let p = p & {amask}; self.cpu_hook(p) == p & m }});\n                // (Kept with the bus's mask in: one AND.)\n                self.sig.gate_mask = if plain {{ m & {amask} }} else {{ 0 }};\n            }}\n            self.sig.gate_mask\n        }}\n        /// An address as it leaves the processor.\n        #[inline]\n        pub fn cpu_addr(&mut self, a: u64) -> u64 {{\n            let m = self.sig.gate_mask;\n            if m != 0 {{ a & m }} else {{ self.cpu_addr_slow(a) }}\n        }}\n        #[cold]\n        #[inline(never)]\n        fn cpu_addr_slow(&mut self, a: u64) -> u64 {{\n            match self.gate_mask() {{ 0 => self.cpu_hook(a), m => a & m }}\n        }}\n        /// `n` bytes from `a` as they leave the processor: where they start,\n        /// when its first and last stay as far apart.\n        #[inline]\n        pub fn cpu_span(&mut self, a: u64, n: u64) -> Option<u64> {{\n            let m = self.sig.gate_mask;\n            if m == 0 {{\n                return self.cpu_span_slow(a, n);\n            }}\n            // (Its first and last bytes differ in no bit the mask clears,\n            // the bus's included: they stay as far apart.)\n            if n <= 1 || (a ^ a.wrapping_add(n - 1)) & !m == 0 {{ Some(a & m) }} else {{ None }}\n        }}\n        #[cold]\n        #[inline(never)]\n        fn cpu_span_slow(&mut self, a: u64, n: u64) -> Option<u64> {{\n            if self.gate_mask() != 0 {{\n                return self.cpu_span(a, n);\n            }}\n            let g = self.cpu_hook(a);\n            if n <= 1 || self.cpu_hook(a.wrapping_add(n - 1)) == g.wrapping_add(n - 1) {{ Some(g) }} else {{ None }}\n        }}\n",
                        ctx_cpu("self")
                    );
                    direct_hooks = (
                        "        if let Some(g) = self.cpu_span(addr, (bits / 8) as u64) {{ if let Some(v) = self.direct_read(g, (bits / 8) as u64) {{ return v; }} }}\n".replace("{{", "{").replace("}}", "}"),
                        "        if let Some(g) = self.cpu_span(addr, (bits / 8) as u64) {{ if self.direct_write(g, (bits / 8) as u64, value) {{ return; }} }}\n".replace("{{", "{").replace("}}", "}"),
                        "        if bits == 8 {{ let g = self.cpu_addr(addr); if let Some(b) = self.direct_fetch(g) {{ return b as u128; }} }}\n".replace("{{", "{").replace("}}", "}"),
                    );
                    gate_code = Some(amask.clone());
                    let _ = write!(
                        gate_bus,
                        "    fn {sn}_addr_key(&self) -> u64 {{ 0{addr_key} }}\n    fn {sn}_addr_mask(&mut self) -> u64 {{ let m = if self.sig.gate_seen == self.sig.addr_gen {{ self.sig.gate_mask }} else {{ self.gate_mask() }}; if m == 0 {{ 0 }} else {{ m | !{amask} }} }}\n"
                    );
                    if self.jit {
                        direct_fwd = format!("    fn direct_peek(&mut self, addr: u64, n: u64) -> Option<u128> {{\n        let g = self.cpu_span(addr, n)?;\n        Board::direct_peek(self, g, n)\n    }}\n    fn direct_poke(&mut self, addr: u64, n: u64, value: u128) -> bool {{\n        match self.cpu_span(addr, n) {{ Some(g) => Board::direct_poke(self, g, n, value), None => false }}\n    }}\n    fn direct_cost(&mut self, addr: u64, n: u64, write: bool) -> Option<u64> {{\n        let g = self.cpu_span(addr, n)?;\n        Board::direct_cost(self, g, n, write)\n    }}\n    fn direct_span(&mut self, addr: u64, len: u64, write: bool) -> Option<(u32, usize)> {{\n        if len == 0 {{ return None; }}\n        let last = addr.checked_add(len - 1)?;\n        if addr & {amask} != addr || last & {amask} != last {{ return None; }}\n        let g = self.cpu_span(addr, len)?;\n        Board::direct_span(self, g, len, write)\n    }}\n    fn direct_cells(&mut self, mem: u32) -> &mut [u8] {{\n        Board::direct_cells(self, mem)\n    }}\n");
                    }
                } else {
                direct_hooks = (
                    format!("        if let Some(v) = self.direct_read(addr & {amask}, (bits / 8) as u64) {{ return v; }}\n"),
                    format!("        if self.direct_write(addr & {amask}, (bits / 8) as u64, value) {{ return; }}\n"),
                    format!("        if bits == 8 {{ if let Some(b) = self.direct_fetch(addr & {amask}) {{ return b as u128; }} }}\n"),
                );
                if self.jit {
                    direct_fwd = format!("    fn direct_peek(&mut self, addr: u64, n: u64) -> Option<u128> {{\n        Board::direct_peek(self, addr & {amask}, n)\n    }}\n    fn direct_poke(&mut self, addr: u64, n: u64, value: u128) -> bool {{\n        Board::direct_poke(self, addr & {amask}, n, value)\n    }}\n    fn direct_cost(&mut self, addr: u64, n: u64, write: bool) -> Option<u64> {{\n        Board::direct_cost(self, addr & {amask}, n, write)\n    }}\n    fn direct_span(&mut self, addr: u64, len: u64, write: bool) -> Option<(u32, usize)> {{\n        if len == 0 {{ return None; }}\n        let last = addr.checked_add(len - 1)?;\n        if addr & {amask} != addr || last & {amask} != last {{ return None; }}\n        Board::direct_span(self, addr, len, write)\n    }}\n    fn direct_cells(&mut self, mem: u32) -> &mut [u8] {{\n        Board::direct_cells(self, mem)\n    }}\n");
                }
                }
            }
            let mut wsum: String = numbered.iter().map(|(_, c)| format!(" + {c}_writes")).collect();
            jit_writes = numbered.iter().map(|(_, c)| format!("std::mem::offset_of!(Board, {}_writes), ", c.trim_start_matches("self."))).collect();
            if gate_code.is_some() {
                // (A change of the address hook's key: what checks code
                // writes sees it, and the trace core then looks at the key.)
                wsum.push_str(" + self.sig.addr_gen");
                jit_writes.push_str("std::mem::offset_of!(Board, sig.addr_gen), ");
            }
            let span_fns = {
                let arms: String = span_cells.iter().enumerate().map(|(k, c)| format!("            {k} => &mut {c}[..],\n")).collect();
                format!("        /// A kernel's block (`rt::bulk`): the direct memory holding all\n        /// `len` bytes from `addr` (a read's; a write's, when `write`,\n        /// none of them recorded code), and where `addr` is in its cells.\n        /// One memory at one cost a unit, as `direct_cost` charges.\n        #[inline]\n        #[allow(unused_variables, dead_code)]\n        pub fn direct_span(&self, addr: u64, len: u64, write: bool) -> Option<(u32, usize)> {{\n        if len == 0 {{ return None; }}\n        let last = addr.checked_add(len - 1)?;\n{spans}        None\n        }}\n        /// A memory `direct_span` named: its cells.\n        #[allow(dead_code)]\n        pub fn direct_cells(&mut self, mem: u32) -> &mut [u8] {{\n            match mem {{\n{arms}            _ => &mut [],\n            }}\n        }}\n")
            };
            let trace_direct = if self.trace.is_some() {
                format!("        /// The trace core: the code page `addr` is in (memory, page), its\n        /// write count, and `n` code bytes' fetches charged as `direct_fetch`\n        /// charges them (false: not all in one direct memory).\n        #[inline]\n        fn direct_code_page(&self, addr: u64) -> Option<u32> {{\n{pages}        None\n        }}\n        #[inline]\n        fn direct_code_stamp(&self, page: u32) -> u32 {{\n            match page >> 24 {{\n{stamps}            _ => 0,\n            }}\n        }}\n        /// Whether a run in `page` recorded at its write count `stamp`, over\n        /// the blocks in `mask`, holds: none of them written since.\n        #[allow(unused_variables)]\n        fn direct_code_fresh(&self, page: u32, mask: u32, stamp: u32) -> bool {{\n            match page >> 24 {{\n{freshes}            _ => false,\n            }}\n        }}\n        #[inline]\n        fn direct_code_writes(&self) -> u64 {{ 0{wsum} }}\n        /// Code bytes' fetches charged, in the memory their page is in.\n        #[inline]\n        fn direct_charge(&mut self, page: u32, addr: u64, n: u32) -> bool {{\n            match page >> 24 {{\n{charges}            _ => false,\n            }}\n        }}\n        /// The JIT core: what charging `n` code bytes from `addr` costs when
        /// the code unit last fetched is not among them (a serial fetch).
        #[allow(dead_code)]
        fn direct_jit_time(&self, page: u32, addr: u64, n: u32) -> Option<clock::Time> {{
            match page >> 24 {{
{jit_times}            _ => None,
            }}
        }}
        /// The JIT core: the code units `n` bytes from `addr` span, and a
        /// unit's time (an overlapped fetch: the unit last fetched is free).
        #[allow(dead_code)]
        fn direct_jit_units(&self, page: u32, addr: u64, n: u32) -> Option<(u64, u64, clock::Time)> {{
            match page >> 24 {{
{jit_units}            _ => None,
            }}
        }}
        fn direct_code_mark(&mut self, page: u32, addr: u64, n: u32) {{\n            let (b0, b1) = (((addr & 0xFFF) >> 7) as u32, (((addr & 0xFFF) + n as u64 - 1) >> 7).min(31) as u32);\n            let bits = (u32::MAX >> (31 - b1)) & (u32::MAX << b0);\n            match page >> 24 {{\n{marks}            _ => {{}}\n            }}\n        }}\n        #[inline]\n        fn direct_skip(&mut self, addr: u64, n: u32) -> bool {{\n        let last = addr.wrapping_add(n as u64 - 1);\n{skips}        false\n        }}\n")
            } else {
                String::new()
            };
            let _ = write!(
                direct,
                "        /// `memory: direct`: `n` bytes at `addr` from a memory that\n        /// declares `direct`, else None.\n        #[inline]\n        #[allow(unused_variables)]\n        fn direct_read(&mut self, addr: u64, n: u64) -> Option<u128> {{\n        let last = addr.wrapping_add(n - 1);\n{reads}        None\n        }}\n        #[inline]\n        #[allow(unused_variables)]\n        fn direct_write(&mut self, addr: u64, n: u64, value: u128) -> bool {{\n        let last = addr.wrapping_add(n - 1);\n{writes}        false\n        }}\n        #[inline]\n        #[allow(unused_variables)]\n        fn direct_fetch(&mut self, addr: u64) -> Option<u8> {{\n{fetches}        self.direct_code = u64::MAX;\n        None\n        }}\n        /// As `direct_read` and `direct_write`, the time not charged (a\n        /// repeated instruction's elements run as a block: their time is\n        /// the caller's).\n        #[inline]\n        #[allow(unused_variables, dead_code)]\n        pub fn direct_peek(&mut self, addr: u64, n: u64) -> Option<u128> {{\n        let last = addr.wrapping_add(n - 1);\n{peeks}        None\n        }}\n        #[inline]\n        #[allow(unused_variables, dead_code)]\n        pub fn direct_poke(&mut self, addr: u64, n: u64, value: u128) -> bool {{\n        let last = addr.wrapping_add(n - 1);\n{pokes}        false\n        }}\n        /// What `direct_read` (`direct_write`, when `write`) would charge.\n        #[inline]\n        #[allow(unused_variables, dead_code)]\n        pub fn direct_cost(&self, addr: u64, n: u64, write: bool) -> Option<u64> {{\n        let last = addr.wrapping_add(n - 1);\n{costs}        None\n        }}\n{span_fns}{trace_direct}{gate_fns}"
            );
        }
        let mut bus_impl = std::mem::take(&mut direct_fwd);
        bus_impl.push_str(&gate_bus);
        for sp in &self.isa.spaces {
            let n = ident(&sp.name);
            let (abits, aty) = match &sp.addr {
                Ty::UInt(b) => (*b, native(*b, false).1),
                _ => return Err(GenError::new("space address type")),
            };
            let amask = mask_literal(abits, "u64");
            let cell = sp.cell_bits;
            for write in [false, true] {
                let mut arms = String::new();
                for h in &cpu.model.handlers {
                    match h.kind {
                        HandlerKind::SpaceRead { space, bits } if !write && space == sp.def => {
                            let _ = writeln!(arms, "            {bits} => self.{cpu_name}.{n}_read_u{bits}(&mut ctx, addr as {aty}) as u128,");
                        }
                        HandlerKind::SpaceWrite { space, bits } if write && space == sp.def => {
                            let (_, vty) = native(bits, false);
                            let _ = writeln!(arms, "            {bits} => self.{cpu_name}.{n}_write_u{bits}(&mut ctx, addr as {aty}, value as {vty}),");
                        }
                        _ => {}
                    }
                }
                let (_, cty) = native(cell, false);
                let shift = if sp.little_endian {
                    format!("i * {cell}")
                } else {
                    format!("(n - 1 - i) * {cell}")
                };
                let is_code = self.isa.istream.as_ref().is_some_and(|i| i.space == sp.def);
                let hook = match (is_code, write) {
                    (false, _) => String::new(),
                    (true, false) => direct_hooks.0.clone(),
                    (true, true) => direct_hooks.1.clone(),
                };
                // Flattening at the processor (above): the access straight
                // to the bridge's variant, where proved.
                let mut hook = hook;
                let mut far = String::new();
                for (space, bits, w, lo, hi, vi, guard) in &cpu_sel {
                    if *space != sp.def || *w != write {
                        continue;
                    }
                    let v = &flat[proc_idx][*vi];
                    let mut ctx = format!("{} {{ sig: &mut self.sig, marks: &mut self.marks", v.name);
                    for &d in &v.devs {
                        let hn = ident(&insts[d].name);
                        let _ = write!(ctx, ", {hn}: Some(&mut self.{hn})");
                    }
                    ctx.push_str(" }");
                    // By the address's place in a bus word, each place its own
                    // copy of the path (the same code, the address's low bits
                    // constants in it): a bus's lanes and what it does a lane
                    // fold to the one lane's, where the path taken whole asks
                    // each lane in turn.
                    let places = |one: &dyn Fn(u32) -> String| -> String {
                        let arms: Vec<String> = (0..4u32).map(|k| format!("{} => {}", if k == 3 { "_".to_string() } else { k.to_string() }, one(k))).collect();
                        format!("match a & 3 {{ {} }}", arms.join(", "))
                    };
                    let call = if write {
                        let (_, vty) = native(*bits, false);
                        format!("let a = (addr & {amask}) as {aty}; {}; return;", places(&|k| format!("self.{cpu_name}.{n}_write_u{bits}(&mut ctx, (a & !3) | {k}, value as {vty})")))
                    } else {
                        format!("let a = (addr & {amask}) as {aty}; return ({}) as u128;", places(&|k| format!("self.{cpu_name}.{n}_read_u{bits}(&mut ctx, (a & !3) | {k})")))
                    };
                    let line = format!("        if bits == {bits} && (addr & {amask}) >= {lo:#x} && (addr & {amask}) <= {hi:#x}{guard} {{ let mut ctx = {ctx}; {call} }}\n");
                    hook.push_str(&line);
                    far.push_str(&line);
                }
                let hook = hook.as_str();
                // From compiled code (which tried direct memory): the
                // flattened paths first. (Inlined into the shims, which pass
                // a constant width: the other widths' paths drop out.)
                if !far.is_empty() {
                    if write {
                        let _ = write!(bus_impl, "    #[inline(always)]\n    fn {n}_write_far(&mut self, addr: u64, bits: u32, value: u128) {{\n{far}        self.{n}_write(addr, bits, value)\n    }}\n");
                    } else {
                        let _ = write!(bus_impl, "    #[inline(always)]\n    fn {n}_read_far(&mut self, addr: u64, bits: u32) -> u128 {{\n{far}        self.{n}_read(addr, bits)\n    }}\n");
                    }
                }
                if write {
                    let _ = write!(
                        bus_impl,
                        "    fn {n}_write(&mut self, addr: u64, bits: u32, value: u128) {{\n{hook}        let mut ctx = {};\n        let addr = addr & {amask};\n        match bits {{\n{arms}            _ => {{\n                let n = bits / {cell};\n                for i in 0..n {{\n                    let a = (addr + i as u64) & {amask};\n                    let v = (value >> ({shift})) as {cty};\n                    self.{cpu_name}.{n}_write_u{cell}(&mut ctx, a as {aty}, v);\n                }}\n            }}\n        }}\n    }}\n",
                        ctx_cpu("self")
                    );
                } else {
                    let _ = write!(
                        bus_impl,
                        "    fn {n}_read(&mut self, addr: u64, bits: u32) -> u128 {{\n{hook}        let mut ctx = {};\n        let addr = addr & {amask};\n        match bits {{\n{arms}            _ => {{\n                let n = bits / {cell};\n                let mut v: u128 = 0;\n                for i in 0..n {{\n                    let a = (addr + i as u64) & {amask};\n                    v |= (self.{cpu_name}.{n}_read_u{cell}(&mut ctx, a as {aty}) as u128) << ({shift});\n                }}\n                v\n            }}\n        }}\n    }}\n",
                        ctx_cpu("self")
                    );
                }
            }
        }
        // Instruction fetches: the fetch handler (else the read handler),
        // timed as code; and retire, which overlaps execution with them.
        if let Some(ist) = &self.isa.istream {
            let sp = self.spaces[&ist.space];
            let n = ident(&sp.name);
            let (abits, aty) = match &sp.addr {
                Ty::UInt(b) => (*b, native(*b, false).1),
                _ => return Err(GenError::new("space address type")),
            };
            let amask = mask_literal(abits, "u64");
            let cell = sp.cell_bits;
            let fetch_bits: Vec<u32> = cpu
                .model
                .handlers
                .iter()
                .filter_map(|h| match h.kind {
                    HandlerKind::SpaceFetch { space, bits } if space == sp.def => Some(bits),
                    _ => None,
                })
                .collect();
            let mut arms = String::new();
            for b in &fetch_bits {
                let _ = writeln!(arms, "            {b} => self.{cpu_name}.{n}_fetch_u{b}(&mut ctx, addr as {aty}) as u128,");
            }
            let cell_fetch = if fetch_bits.contains(&cell) {
                format!("self.{cpu_name}.{n}_fetch_u{cell}(&mut ctx, a as {aty})")
            } else {
                format!("self.{cpu_name}.{n}_read_u{cell}(&mut ctx, a as {aty})")
            };
            let shift = if sp.little_endian {
                format!("i * {cell}")
            } else {
                format!("(n - 1 - i) * {cell}")
            };
            let _ = write!(
                bus_impl,
                "    fn {n}_fetch(&mut self, addr: u64, bits: u32) -> u128 {{\n{}        let t0 = self.sig.now;\n        let v = {{\n            let mut ctx = {};\n            let addr = addr & {amask};\n            match bits {{\n{arms}                _ => {{\n                    let n = bits / {cell};\n                    let mut v: u128 = 0;\n                    for i in 0..n {{\n                        let a = (addr + i as u64) & {amask};\n                        v |= ({cell_fetch} as u128) << ({shift});\n                    }}\n                    v\n                }}\n            }}\n        }};\n        self.code_time += self.sig.now - t0;\n        v\n    }}\n",
                direct_hooks.2,
                ctx_cpu("self")
            );
            // (Code pages and fetches through the processor's address hook.)
            let (g0, g1) = if gate_code.is_some() { ("self.cpu_addr(", ")") } else { ("", "") };
            if self.trace.is_some() {
                let _ = write!(
                    bus_impl,
                    "    #[inline]\n    fn {n}_code_page(&mut self, addr: u64) -> Option<u32> {{ let a = {g0}addr & {amask}{g1}; self.direct_code_page(a) }}\n    #[inline]\n    fn {n}_code_stamp(&mut self, page: u32) -> u32 {{ self.direct_code_stamp(page) }}\n    fn {n}_code_fresh(&mut self, page: u32, mask: u32, stamp: u32) -> bool {{ self.direct_code_fresh(page, mask, stamp) }}\n    #[inline]\n    fn {n}_code_writes(&mut self) -> u64 {{ self.direct_code_writes() }}\n    fn {n}_code_mark(&mut self, page: u32, addr: u64, n: u32) {{ self.direct_code_mark(page, addr, n) }}\n    #[inline(always)]\n    fn {n}_fetch_page(&mut self, page: u32, addr: u64, n: u32) {{\n        let a = {g0}addr & {amask}{g1};\n        if !self.direct_charge(page, a, n) {{ self.{n}_fetch_skip(addr, n); }}\n    }}\n    #[inline]\n    fn {n}_fetch_skip(&mut self, addr: u64, n: u32) {{\n        let a = {g0}addr & {amask}{g1};\n        if self.direct_skip(a, n) {{ return; }}\n        for i in 0..n {{ self.{n}_fetch(addr.wrapping_add(i as u64), 8); }}\n    }}\n"
                );
            }
            let _ = write!(
                bus_impl,
                "    #[inline]\n    fn after_step(&mut self) {{ self.board_sync(); }}\n    #[inline]\n    fn halted_cycle(&mut self) {{ self.sig.now += clock::C{cpu_clock}; }}\n"
            );
            if self.jit {
                // External fns the processor model answers with a wire level
                // (`return port;`): their signal's offset.
                let mut exts = String::new();
                for h in &cpu.model.handlers {
                    let HandlerKind::Extern { def } = &h.kind else { continue };
                    let [st] = h.body.stmts.as_slice() else { continue };
                    let hir::StmtKind::Return(Some(x)) = &st.kind else { continue };
                    let hir::ExprKind::Port(_, pi, false) = &x.kind else { continue };
                    let src = sys.wires.iter().find(|w| w.target == (proc_idx as u32, *pi)).map(|w| &w.source);
                    match src {
                        Some(hir::WireSource::Port((si, sp))) => {
                            let _ = writeln!(
                                exts,
                                "            {:?} => Some(Ok(std::mem::offset_of!(Board, sig.w_{}_{}))),",
                                self.prog.item_name(*def),
                                ident(&insts[*si as usize].name),
                                ident(&insts[*si as usize].comp.ports[*sp as usize].name)
                            );
                        }
                        // Strapped, or not driven (its type's default).
                        Some(hir::WireSource::Const(v)) => {
                            let _ = writeln!(exts, "            {:?} => Some(Err({})),", self.prog.item_name(*def), *v as u128);
                        }
                        None => {
                            let _ = writeln!(exts, "            {:?} => Some(Err(0)),", self.prog.item_name(*def));
                        }
                    }
                }
                // The devices whose deadlines `sync: quantum` keeps: those
                // that raise signals (an interrupt, a reset) or master a bus
                // (DMA writes memory the processor reads without catching
                // anything up). The others are seen only through their
                // ports, which catch them up, so they may wait.
                let emits = |ii: usize| -> bool {
                    let m = insts[ii].model;
                    let hit = std::cell::Cell::new(false);
                    for b in m.handlers.iter().map(|h| &h.body).chain(m.fns.iter().map(|f| &f.body)) {
                        hir::visit_block(b, &mut |st| hit.set(hit.get() | matches!(st.kind, hir::StmtKind::Emit { .. })), &mut |_| {});
                    }
                    hit.get()
                };
                let mut urgent = String::new();
                let mut always = false;
                for (ii, i) in insts.iter().enumerate() {
                    if ii == proc_idx || !(emits(ii) || dev_masters.contains(&ii)) {
                        continue;
                    }
                    let n = ident(&i.name);
                    for (ti, clock, _) in ticks.iter().filter(|t| t.0 == ii) {
                        if scheduled.contains(&(*ti, *clock)) {
                            let _ = writeln!(urgent, "        if self.marks.due_{n}_{} < d {{ d = self.marks.due_{n}_{}; }}", method_tick(i.comp, *clock), method_tick(i.comp, *clock));
                        } else {
                            always = true;
                        }
                    }
                }
                if always {
                    bus_impl.push_str("    fn jit_urgent_due(&self) -> u64 {\n        0\n    }\n");
                } else {
                    let _ = write!(bus_impl, "    fn jit_urgent_due(&self) -> u64 {{\n        let mut d = u64::MAX;\n{urgent}        d\n    }}\n");
                }
                let _ = write!(bus_impl, "    fn jit_ext(name: &str) -> Option<Result<usize, u128>> {{\n        match name {{\n{exts}            _ => None,\n        }}\n    }}\n");
                let _ = write!(bus_impl, "    fn jit_mems() -> &'static [JitMem] {{\n        Board::JIT_MEMS\n    }}\n    fn jit_mem_ptrs(&self, out: &mut [u64; 8]) {{\n        let _ = &out;\n{}    }}\n    #[allow(unused_variables)]\n    fn jit_code_hit(&mut self, mem: u32, k: usize) {{\n        match mem {{\n{}            _ => {{}}\n        }}\n    }}\n", jit_ptrs, jit_hits);
                bus_impl.push_str("    fn jit_board() -> Option<JitBoard> {\n        Board::JIT_BOARD\n    }\n    fn jit_fetch_time(&self, page: u32, addr: u64, n: u32) -> Option<u64> {\n        if Board::JIT_BOARD.is_some_and(|b| b.serial) { self.direct_jit_time(page, addr, n) } else { None }\n    }\n    fn jit_fetch_units(&self, page: u32, addr: u64, n: u32) -> Option<(u64, u64, u64)> {\n        self.direct_jit_units(page, addr, n)\n    }\n");
            }
            if cpu.model.handlers.iter().any(|h| matches!(h.kind, HandlerKind::Reset)) {
                let _ = write!(
                    bus_impl,
                    "    /// The processor alone is reset: its model too.\n    fn processor_reset(&mut self) {{\n        let mut ctx = {};\n        self.{cpu_name}.on_reset(&mut ctx);\n        self.code_time = 0;\n    }}\n",
                    ctx_cpu("self")
                );
            }
            if cpu_retire {
                let _ = write!(
                    bus_impl,
                    "    /// The processor model times the instruction from its schedule.\n    fn retire(&mut self, _cycles: u32, schedule: Schedule) {{\n        let c = {{\n            let mut ctx = {};\n            self.{cpu_name}.on_retire(&mut ctx, schedule)\n        }};\n        self.sig.now += c as clock::Time * clock::C{cpu_clock};\n        self.code_time = 0;\n    }}\n",
                    ctx_cpu("self")
                );
            } else if self.isa.serial_fetch {
                let _ = write!(
                bus_impl,
                "    /// The board times instructions from their cycles: no schedule.\n    const SCHEDULE: bool = false;\n    /// Code fetches are serial with execution (`fetch => serial`): the\n    /// instruction's cycles follow them, and the next fetch is charged even\n    /// at the address of the last.\n    fn retire(&mut self, cycles: u32, _schedule: Schedule) {{\n        self.sig.now += cycles as clock::Time * clock::C{cpu_clock};\n        self.code_time = 0;\n        self.direct_code = u64::MAX;\n    }}\n"
            );
            } else {
                let _ = write!(
                bus_impl,
                "    /// The board times instructions from their cycles: no schedule.\n    const SCHEDULE: bool = false;\n    /// The instruction's execution overlaps its code fetches: charge what\n    /// exceeds them.\n    fn retire(&mut self, cycles: u32, _schedule: Schedule) {{\n        let x = cycles as clock::Time * clock::C{cpu_clock};\n        if x > self.code_time {{\n            self.sig.now += x - self.code_time;\n        }}\n        self.code_time = 0;\n    }}\n"
            );
            }
        }
        for f in self.isa.fns.iter().filter(|f| f.external) {
            let cx = Cx {
                locals: &f.locals,
                fallible: false,
                recv: "self",
                ops: None,
                comp: None,
                opt: false,
            };
            let mut ps = String::new();
            let mut args = String::new();
            for p in &f.params {
                let n = self.local_name(&cx, *p);
                let _ = write!(ps, ", {n}: {}", self.rty(&f.locals[*p as usize].ty)?);
                let _ = write!(args, ", {n}");
            }
            let _ = write!(
                bus_impl,
                "    fn ext_{0}(&mut self{ps}) -> {1} {{\n        let mut ctx = {2};\n        self.{cpu_name}.ext_{0}(&mut ctx{args})\n    }}\n",
                ident(&f.name),
                self.rty(&f.ret)?,
                ctx_cpu("self")
            );
        }
        let _ = write!(
            o,
            "    /// Every component model, the time and the signal levels: the processor's bus.\n    #[derive(Clone, Debug)]\n    pub struct Board {{\n{fields}    }}\n    impl Board {{\n        pub fn new() -> Board {{\n            Board {{\n{init}            }}\n        }}\n{direct}    }}\n    impl Bus for Board {{\n{bus_impl}    }}\n"
        );

        // Reset, sync and signal delivery.
        let mut reset = String::new();
        for (ii, i) in insts.iter().enumerate() {
            if !i
                .model
                .handlers
                .iter()
                .any(|h| h.kind == HandlerKind::Reset)
            {
                continue;
            }
            let n = ident(&i.name);
            let _ = writeln!(
                reset,
                "        {{ let mut c = {}; b.{n}.on_reset(&mut c); }}",
                ctx_for(ii, "b", None)
            );
        }
        let mut sync = String::new();
        // Every device's deadlines, when every device that ticks is
        // scheduled: `sync` then waits for the least of them.
        let mut all_dues: Option<Vec<String>> = Some(Vec::new());
        for (ii, inst) in insts.iter().enumerate() {
            let c = catch_from(ii, "b", false);
            if c.is_empty() {
                continue;
            }
            let mine: Vec<&(usize, Option<u32>, u32)> =
                ticks.iter().filter(|t| t.0 == ii).collect();
            let all_scheduled = mine.iter().all(|t| scheduled.contains(&(ii, t.1)));
            if all_scheduled {
                let n = ident(&inst.name);
                let dues: Vec<String> = mine
                    .iter()
                    .map(|t| {
                        format!(
                            "b.sig.now >= b.marks.due_{n}_{}",
                            method_tick(inst.comp, t.1)
                        )
                    })
                    .collect();
                let _ = writeln!(sync, "            if {} {{ {c}}}", dues.join(" || "));
                if let Some(a) = all_dues.as_mut() {
                    a.extend(mine.iter().map(|t| format!("b.marks.due_{n}_{}", method_tick(inst.comp, t.1))));
                }
            } else {
                let _ = writeln!(sync, "            {c}");
                all_dues = None;
            }
        }
        // With every deadline known, nothing is due before the least of
        // them: `sync` returns at once until then (unless an edge waits).
        let (sync_gate, sync_next) = match all_dues.filter(|a| !a.is_empty()) {
            Some(a) => {
                let mut next = format!("            let b = &mut self.{cpu_name}.bus;\n            let mut d = {};\n", a[0]);
                for x in &a[1..] {
                    let _ = writeln!(next, "            if {x} < d {{ d = {x}; }}");
                }
                next.push_str("            b.marks.next_due = d;\n");
                (
                    "            if b.sig.now < b.marks.next_due && b.sig.events.is_empty() { return; }\n".to_string(),
                    next,
                )
            }
            None => (String::new(), String::new()),
        };
        let mut all = String::new();
        for ii in 0..insts.len() {
            let c = catch_from(ii, "b", false);
            if !c.is_empty() {
                let _ = writeln!(all, "            {c}");
            }
        }
        // Waking a device: catch it up before an edge reaches it, and make
        // it due after, so it recomputes its deadline.
        let wake = |ii: usize| -> (String, String) {
            let before = catch_from(ii, "b", false);
            let n = ident(&insts[ii].name);
            let after: String = scheduled
                .iter()
                .filter(|(i, _)| *i == ii)
                .map(|(_, clock)| {
                    format!(
                        " b.marks.due_{n}_{} = 0; b.marks.next_due = 0;",
                        method_tick(insts[ii].comp, *clock)
                    )
                })
                .collect();
            (before, after)
        };
        // `observe`: the run's observations, gathered at its end.
        let mut observe = String::new();
        let mut observe_names = String::new();
        for (k, o) in sys.observes.iter().enumerate() {
            let name = &o.name;
            let _ = write!(observe_names, "{name:?}, ");
            let entries = match (&o.at, &o.what) {
                (hir::ObservedAt::Halt, _) | (_, hir::Observed::Now) => {
                    let (values, bytes) = match &o.what {
                        hir::Observed::Now => ("[now].into_iter()".to_string(), 16),
                        hir::Observed::State(ii, _) | hir::Observed::Mem(ii, _) => {
                            let i = &insts[*ii as usize];
                            self.observe_values(i.model, &o.what, &format!("b.{}", ident(&i.name)), name)?
                        }
                    };
                    format!("vec![rt::observe::snapshot({values}, {bytes}, {}, {})]", o.by, o.cell)
                }
                (_, hir::Observed::State(ii, _) | hir::Observed::Mem(ii, _)) => format!("b.{}.observed.of({k})", ident(&insts[*ii as usize].name)),
            };
            let _ = writeln!(observe, "                ({name:?}.to_string(), {entries}),");
        }
        // A saved state (SPEC 12.2): the processor's part, the signals and
        // marks, the board's own, and each component's states and memories.
        let mut save_devs = String::new();
        let mut load_devs = String::new();
        let mut observe_on = String::new();
        for i in insts.iter() {
            let n = ident(&i.name);
            let _ = writeln!(save_devs, "            w.section(\"dev.{n}\", |o| b.{n}.save(o));");
            let _ = writeln!(load_devs, "            r.section(\"dev.{n}\", |i| b.{n}.load(i))?;");
            if i.model.memo.is_some() {
                let _ = writeln!(load_devs, "            b.{n}.memo_clear();");
            }
            if self.observe_hooks.borrow().iter().any(|(k, code)| k.0 == i.comp.def && code.contains("observed")) {
                let _ = writeln!(load_devs, "            b.{n}.observed = rt::observe::Log::new(b.{n}.observed.on);");
                let _ = writeln!(observe_on, "            b.{n}.observed = rt::observe::Log::new(on);");
            }
        }
        // Host entry points: a model's fns with a live context.
        let mut with = String::new();
        for (ii, i) in insts.iter().enumerate() {
            let n = ident(&i.name);
            let cname = ident(&i.comp.name);
            let catch = catch_from(ii, "b", false);
            let ctx = ctx_for(ii, "b", None);
            let due = make_due(ii, "b", false);
            let _ = write!(
                with,
                "        /// Call into `{n}` with a live context: how the embedding program\n        /// reaches its model fns (host input). The device is caught up first,\n        /// made due after, and the signal edges it raises are delivered.\n        pub fn with_{n}<R>(&mut self, f: impl FnOnce(&mut {cname}, &mut Ctx_{n}<'_>) -> R) -> R {{\n            let r = {{\n                let b = &mut self.{cpu_name}.bus;\n                {catch}\n                let r = {{ let mut c = {ctx}; f(&mut b.{n}, &mut c) }};\n               {due}\n                r\n            }};\n            self.deliver();\n            r\n        }}\n"
            );
        }
        if self.jit {
            let board = if cpu_retire || !prof.is_some_and(|p| p.direct_memory) {
                "None".to_string()
            } else {
                format!(
                    "Some(JitBoard {{ now: std::mem::offset_of!(Board, sig.now), code_time: std::mem::offset_of!(Board, code_time), direct_code: std::mem::offset_of!(Board, direct_code), writes: &[{jit_writes}], clock: clock::C{cpu_clock}, serial: {}, due: {}, pending: std::mem::offset_of!(Board, sig.pending), events: {}, idle: {} }})",
                    self.isa.serial_fetch,
                    if sync_gate.is_empty() { "None" } else { "Some(std::mem::offset_of!(Board, marks.next_due))" },
                    !events.is_empty(),
                    sync.trim().is_empty()
                )
            };
            let _ = write!(
                o,
                "    impl Board {{\n        /// How this board keeps time, for the JIT core.\n        pub const JIT_BOARD: Option<JitBoard> = {board};\n        /// Its direct memory in the istream space, for the JIT core.\n        pub const JIT_MEMS: &'static [JitMem] = &[{}];\n    }}\n", if board == "None" { String::new() } else { jit_mems.clone() }
            );
        }
        let mut deliver = String::new();
        for (bi, sd, f, pty) in &sig_names {
            let b = &sys.buses[*bi];
            let mut calls = String::new();
            let ports: Vec<hir::InstPort> = b
                .masters
                .iter()
                .copied()
                .chain(b.slaves.iter().map(|(p, _)| *p))
                .collect();
            for (ii, pi) in ports {
                let i = &insts[ii as usize];
                let has = i.model.handlers.iter().any(|h| matches!(h.kind, HandlerKind::Signal { port, signal } if port == pi && signal == *sd));
                if !has {
                    continue;
                }
                let n = ident(&i.name);
                let arg = match pty {
                    Some(t) => format!("i as {t}, "),
                    None => String::new(),
                };
                let (before, after) = wake(ii as usize);
                let _ = writeln!(
                    calls,
                    "                    {before}{{ let mut c = {}; b.{n}.on_{}_{}(&mut c, {arg}v); }}{after}",
                    ctx_for(ii as usize, "b", None),
                    ident(&i.comp.ports[pi as usize].name),
                    ident(&self.prog.item_name(*sd))
                );
            }
            let _ = writeln!(
                deliver,
                "                Event::{f}(i, v) => {{\n{calls}                }}"
            );
        }
        for (si, src) in insts.iter().enumerate() {
            for (sp, p) in src.comp.ports.iter().enumerate() {
                if !matches!(p.kind, PortKind::Out(_)) {
                    continue;
                }
                let f = format!("w_{}_{}", ident(&src.name), ident(&p.name));
                let mut calls = String::new();
                for w in &sys.wires {
                    if w.source != hir::WireSource::Port((si as u32, sp as u32)) {
                        continue;
                    }
                    let (ti, tp) = w.target;
                    let t = &insts[ti as usize];
                    if !t
                        .model
                        .handlers
                        .iter()
                        .any(|h| h.kind == HandlerKind::Input { port: tp })
                    {
                        continue;
                    }
                    let (before, after) = wake(ti as usize);
                    let _ = writeln!(
                        calls,
                        "                    {before}{{ let v = b.sig.{f}; let mut c = {}; b.{}.on_{}(&mut c, v); }}{after}",
                        ctx_for(ti as usize, "b", None),
                        ident(&t.name),
                        ident(&t.comp.ports[tp as usize].name)
                    );
                }
                let _ = writeln!(
                    deliver,
                    "                Event::{f} => {{\n{calls}                }}"
                );
            }
        }
        // The trace core: runs forgotten at reset, and when the host has
        // written code memory or the processor's state directly.
        let sync_next_board = sync_next.replace(&format!("let b = &mut self.{cpu_name}.bus;"), "let b = &mut *self;");
        // With the JIT core, `stop` is checked between bursts (a step, and
        // the rest of a compiled run it entered).
        let run_loop = if self.jit {
            "            let mut n = 0;\n            while n < max {{\n                if stop(self) {{\n                    return Ok(n);\n                }}\n                n += self.CPU.jit_burst(max - n)?;\n            }}\n            Ok(n)\n".replace("{{", "{").replace("}}", "}").replace("CPU", &cpu_name)
        } else if self.trace.is_some() {
            // The trace core: a run being replayed, its steps in the replay
            // loop (`stop` checked between its bursts, as the JIT core's);
            // else a step.
            "            let mut n = 0;\n            while n < max {\n                if stop(self) {\n                    return Ok(n);\n                }\n                let k = self.CPU.trace_burst(max - n)?;\n                if k == 0 {\n                    self.step()?;\n                    n += 1;\n                } else {\n                    n += k;\n                }\n            }\n            Ok(n)\n".replace("CPU", &cpu_name)
        } else {
            "            for n in 0..max {\n                if stop(self) {\n                    return Ok(n);\n                }\n                self.step()?;\n            }\n            Ok(max)\n".to_string()
        };
        let (trace_reset, code_changed) = if self.trace.is_some() {
            (
                format!("            self.{cpu_name}.trace_clear();\n"),
                format!("        /// The host wrote memory or the processor's state directly: the\n        /// trace core's runs are forgotten.\n        pub fn code_changed(&mut self) {{ self.{cpu_name}.trace_clear(); }}\n        /// The trace core's counts (`tr_stat`): runs kept in an empty slot,\n        /// over the same run (without, with code), over another (without, with\n        /// code); compiles when hot, for the optimised tier; guards given up on.\n        pub fn trace_counts(&self) -> [u64; 12] {{ self.{cpu_name}.tr_stat }}\n        /// The trace core's runs, the `top` that made most steps (`trace_report`).\n        pub fn trace_report(&self, top: usize) -> String {{ self.{cpu_name}.trace_report(top) }}\n"),
            )
        } else {
            (String::new(), "        /// The host wrote memory or the processor's state directly (nothing\n        /// is kept from them with this core).\n        pub fn code_changed(&mut self) {}\n        /// The trace core's counts (none with this core).\n        pub fn trace_counts(&self) -> [u64; 12] { [0; 12] }\n        /// The trace core's runs (none with this core).\n        pub fn trace_report(&self, _top: usize) -> String { String::new() }\n".to_string())
        };
        let _ = write!(
            o,
            r#"    /// The system around its processor `{cpu_name}`.
    #[derive(Clone, Debug)]
    pub struct System {{
        pub {cpu_name}: {isa_name}<Board>,
    }}
    impl System {{
        /// A system after reset.
        pub fn new() -> System {{
            let mut s = System {{ {cpu_name}: {isa_name}::with_bus(Board::new()) }};
            s.reset();
            s
        }}
        pub fn board(&mut self) -> &mut Board {{
            &mut self.{cpu_name}.bus
        }}
        /// Time in units of `BASE_NUM / BASE_DEN` seconds.
        pub fn now(&self) -> clock::Time {{
            self.{cpu_name}.bus.sig.now
        }}
        pub fn seconds(&self) -> f64 {{
            self.now() as f64 * BASE_NUM as f64 / BASE_DEN as f64
        }}
        /// Every model's `on reset`, then the processor's.
        pub fn reset(&mut self) {{
            let b = &mut self.{cpu_name}.bus;
{reset}            self.{cpu_name}.reset();
{trace_reset}            self.deliver();
        }}
{code_changed}
        /// One instruction (or an interrupt taken at the boundary), then
        /// every device caught up to the present. A halted processor
        /// spends one cycle of its clock waiting.
        pub fn step(&mut self) -> Result<(), Fault> {{
            let was_halted = self.{cpu_name}.halted;
            let r = self.{cpu_name}.step();
            if was_halted && self.{cpu_name}.halted {{
                self.{cpu_name}.bus.sig.now += clock::C{cpu_clock};
            }}
            self.sync();
            r
        }}
        /// Run until the processor halts or `max` steps have run; returns
        /// how many ran.
        pub fn run(&mut self, max: u64) -> Result<u64, Fault> {{
            self.run_until(max, |s| s.{cpu_name}.halted)
        }}
        /// Run until `stop` holds (checked before each step) or `max` steps
        /// have run; returns how many ran.
        pub fn run_until(&mut self, max: u64, mut stop: impl FnMut(&mut System) -> bool) -> Result<u64, Fault> {{
{run_loop}        }}
        /// The system's observables (`observe`), by name.
        pub const OBSERVABLES: &'static [&'static str] = &[{observe_names}];
        /// The machine's state as its description declares it (SPEC 12.2):
        /// the processor's registers and mode, every component's states and
        /// memories, the signals and the time. Taken between steps, with the
        /// signal edges delivered. Any profile's build of this system loads
        /// it.
        pub fn save_state(&mut self) -> Vec<u8> {{
            use rt::state::Save;
            self.deliver();
            assert!(self.{cpu_name}.bus.sig.events.is_empty(), "edges still to deliver");
            let mut w = rt::state::Writer::new();
            w.section("cpu", |o| self.{cpu_name}.save_core(o));
            let b = &self.{cpu_name}.bus;
            w.section("signals", |o| b.sig.save(o));
            w.section("marks", |o| b.marks.save(o));
            w.section("board", |o| {{ b.code_time.save(o); b.direct_code.save(o); }});
{save_devs}            w.finish()
        }}
        /// Puts the machine in a saved state (`save_state`). What a build
        /// keeps beside the state is forgotten or worked out again: memos,
        /// runs and compiled code, the address mask, the next deadline, the
        /// observations so far.
        pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {{
            use rt::state::Save;
            let r = rt::state::Reader::new(data)?;
            r.section("cpu", |i| self.{cpu_name}.load_core(i))?;
            let b = &mut self.{cpu_name}.bus;
            r.section("signals", |i| b.sig.load(i))?;
            r.section("marks", |i| b.marks.load(i))?;
            r.section("board", |i| b.code_time.load(i) && b.direct_code.load(i))?;
{load_devs}            b.sig.events.clear();
            b.sig.pending = false;
            b.sig.gate_seen = u64::MAX;
            b.sig.gate_mask = 0;
            b.marks.next_due = 0;
            self.code_changed();
            Ok(())
        }}
        /// Whether the system's observables are recorded as it runs (SPEC
        /// 12.1; off from reset: a run that is not compared records none).
        /// Turning it on or off forgets what was recorded.
        pub fn observe(&mut self, on: bool) {{
            let b = &mut self.{cpu_name}.bus;
            let _ = (&b, on);
{observe_on}        }}
        /// The run's observations (SPEC 12.1), at its end: every device
        /// caught up, then each observable's entries: what its trigger
        /// recorded as the machine ran, or a snapshot now.
        pub fn observe_run(&mut self) -> rt::observe::Run {{
            let now = self.now() as u128;
            self.catch_up_all();
            let b = &self.{cpu_name}.bus;
            let _ = (&b, now);
            rt::observe::Run {{ observables: vec![
{observe}            ] }}
        }}
{with}        /// Catch every device up to the present, scheduled or not (before
        /// the host reads a device's state directly), and deliver edges.
        pub fn catch_up_all(&mut self) {{
            let b = &mut self.{cpu_name}.bus;
{all}            self.deliver();
        }}
        /// Catch up every device that is due (a scheduled `on tick` runs
        /// only when its deadline has passed) and deliver signal edges.
        pub fn sync(&mut self) {{
            self.{cpu_name}.bus.board_sync();
        }}
        fn deliver(&mut self) {{
            self.{cpu_name}.bus.board_deliver();
        }}
    }}
    impl Board {{
        /// `System::sync`: the devices due caught up, and signal edges
        /// delivered. (The test that none is due, inline at every step; the
        /// rest, out of line.)
        #[inline(always)]
        pub fn board_sync(&mut self) {{
            let b = &mut *self;
{sync_gate}            b.board_sync_due();
        }}
        #[inline(never)]
        fn board_sync_due(&mut self) {{
            let b = &mut *self;
{sync}            b.board_deliver();
{sync_next_board}        }}
        /// Signal edges delivered to the ports that observe them.
        pub fn board_deliver(&mut self) {{
            let b = &mut *self;
            let mut rounds = 0;
            while !b.sig.events.is_empty() {{
                rounds += 1;
                assert!(rounds < 1000, "signal edges did not settle");
                // (The edges raised so far, in a buffer of the board's: the
                // ones their delivery raises wait for the next round, in the
                // buffer this round's were raised in. Neither is freed.)
                let mut batch = std::mem::take(&mut b.delivering);
                std::mem::swap(&mut batch, &mut b.sig.events);
                for e in batch.drain(..) {{
                    match e {{
{deliver}                    }}
                }}
                if b.delivering.capacity() == 0 {{
                    b.delivering = batch;
                }}
            }}
            b.sig.pending = false;
        }}
    }}
    impl Default for System {{
        fn default() -> System {{
            System::new()
        }}
    }}
}}
"#
        );
        self.out.push_str(&o);
        Ok(())
    }
}

impl Gen<'_> {
    /// For a component that steps a processor: `run_core`, and the bus that
    /// processor is on for the time of a run: its spaces and its externs
    /// answered by the component's handlers, with the component's ports.
    fn stepped_bus(&self, comp: &hir::ComponentInfo, isa: DefId, module: &str) -> R<String> {
        let name = ident(&comp.name);
        let info = self.hir.isas.iter().find(|i| i.def == isa).ok_or_else(|| GenError::new("isa was not checked (errors earlier)"))?;
        let model = comp.model.as_ref().unwrap();
        let mut s = format!(
            "impl {name} {{\n    /// `step_processor(n)`: the processor stepped on this component's handlers for `n`\n    /// cycles of its timing, or until it halts; the cycles spent.\n    pub fn run_core<P: {name}Ports>(&mut self, ctx: &mut P, n: u32) -> u32 {{\n        let Some(core) = self.core.take() else {{ return 0 }};\n        let (mut live, parked) = core.rebus(Stepped{name} {{ dev: self, ctx }});\n        live.halted = false;\n        let mut spent = 0u32;\n        while spent < n && !live.halted {{\n            let _ = live.step();\n            spent += live.cycles.max(1);\n        }}\n        let (core, on) = live.rebus(parked);\n        on.dev.core = Some(core);\n        spent\n    }}\n}}\n/// The bus `{name}`'s processor is on while it runs.\npub struct Stepped{name}<'a, P: {name}Ports> {{\n    pub dev: &'a mut {name},\n    pub ctx: &'a mut P,\n}}\nimpl<'a, P: {name}Ports> {module}::Bus for Stepped{name}<'a, P> {{\n    const SCHEDULE: bool = false;\n"
        );
        for sp in &info.spaces {
            let n = ident(&sp.name);
            let (abits, aty) = match &sp.addr {
                Ty::UInt(b) => (*b, native(*b, false).1),
                _ => return Err(GenError::new("space address type")),
            };
            let amask = mask_literal(abits, "u64");
            let cell = sp.cell_bits;
            let shift = if sp.little_endian { format!("i * {cell}") } else { format!("(n - 1 - i) * {cell}") };
            let (_, cty) = native(cell, false);
            let has = |write: bool| model.handlers.iter().any(|h| match h.kind {
                HandlerKind::SpaceRead { space, bits } => !write && space == sp.def && bits == cell,
                HandlerKind::SpaceWrite { space, bits } => write && space == sp.def && bits == cell,
                _ => false,
            });
            if !has(false) || !has(true) {
                return Err(GenError::new(format!("`{}` steps a processor: it needs `on {n}.read_u{cell}` and `on {n}.write_u{cell}`", comp.name)));
            }
            let mut rd = String::new();
            let mut wr = String::new();
            for h in &model.handlers {
                match h.kind {
                    HandlerKind::SpaceRead { space, bits } if space == sp.def && bits != cell => {
                        let _ = writeln!(rd, "            {bits} => self.dev.{n}_read_u{bits}(&mut *self.ctx, addr as {aty}) as u128,");
                    }
                    HandlerKind::SpaceWrite { space, bits } if space == sp.def && bits != cell => {
                        let (_, vty) = native(bits, false);
                        let _ = writeln!(wr, "            {bits} => self.dev.{n}_write_u{bits}(&mut *self.ctx, addr as {aty}, value as {vty}),");
                    }
                    _ => {}
                }
            }
            let _ = write!(
                s,
                "    fn {n}_read(&mut self, addr: u64, bits: u32) -> u128 {{\n        let addr = addr & {amask};\n        match bits {{\n{rd}            _ => {{\n                let n = bits / {cell};\n                let mut v: u128 = 0;\n                for i in 0..n {{\n                    let a = (addr + i as u64) & {amask};\n                    v |= (self.dev.{n}_read_u{cell}(&mut *self.ctx, a as {aty}) as u128) << ({shift});\n                }}\n                v\n            }}\n        }}\n    }}\n    fn {n}_write(&mut self, addr: u64, bits: u32, value: u128) {{\n        let addr = addr & {amask};\n        match bits {{\n{wr}            _ => {{\n                let n = bits / {cell};\n                for i in 0..n {{\n                    let a = (addr + i as u64) & {amask};\n                    self.dev.{n}_write_u{cell}(&mut *self.ctx, a as {aty}, (value >> ({shift})) as {cty});\n                }}\n            }}\n        }}\n    }}\n"
            );
        }
        for f in info.fns.iter().filter(|f| f.external) {
            let mut ps = String::new();
            let mut args = String::new();
            for (k, p) in f.params.iter().enumerate() {
                let _ = write!(ps, ", a{k}: {}", self.rty(&f.locals[*p as usize].ty)?);
                let _ = write!(args, ", a{k}");
            }
            let _ = write!(s, "    fn ext_{0}(&mut self{ps}) -> {1} {{\n        self.dev.ext_{0}(&mut *self.ctx{args})\n    }}\n", ident(&f.name), self.rty(&f.ret)?);
        }
        s.push_str("}\n");
        Ok(s)
    }

    /// The processor model's `on <space>.address` hook for `space`, if it
    /// has one: the input wire ports it reads, through the model fns it
    /// calls (its key, `<space>_addr_key`). It must be a fn of the address
    /// and those wires alone, for an emulator's direct memory to apply it
    /// where the model's handlers are bypassed, and the JIT core to compile
    /// a run for each value of its key.
    pub(super) fn addr_hook(&self, comp: &hir::ComponentInfo, space: DefId) -> R<Option<Vec<u32>>> {
        let Some(model) = comp.model.as_ref() else { return Ok(None) };
        let Some(h) = model.handlers.iter().find(|h| h.kind == HandlerKind::SpaceAddress { space }) else {
            return Ok(None);
        };
        let mut wires: Vec<u32> = Vec::new();
        let mut bad: Option<String> = None;
        let mut seen: Vec<u32> = Vec::new();
        let mut todo: Vec<&hir::Block> = vec![&h.body];
        while let Some(b) = todo.pop() {
            let mut calls: Vec<u32> = Vec::new();
            hir::visit_block(b, &mut |_| {}, &mut |x| match &x.kind {
                hir::ExprKind::Port(_, pi, false) => {
                    if matches!(comp.ports[*pi as usize].kind, PortKind::In(_) | PortKind::AsyncIn(_)) {
                        if !wires.contains(pi) {
                            wires.push(*pi);
                        }
                    } else {
                        bad.get_or_insert_with(|| format!("reads `{}`, not an input wire", comp.ports[*pi as usize].name));
                    }
                }
                hir::ExprKind::Port(_, pi, true) => {
                    bad.get_or_insert_with(|| format!("drives `{}`", comp.ports[*pi as usize].name));
                }
                hir::ExprKind::State(_, i) => {
                    bad.get_or_insert_with(|| format!("reads the state `{}`", model.states[*i as usize].name));
                }
                hir::ExprKind::ModelMem(..) => {
                    bad.get_or_insert_with(|| "reads the model's memory".into());
                }
                hir::ExprKind::BusCall(..) | hir::ExprKind::SignalLevel(..) => {
                    bad.get_or_insert_with(|| "reaches a bus".into());
                }
                hir::ExprKind::ModelFnCall(i, _) => calls.push(*i),
                _ => {}
            });
            for i in calls {
                if !seen.contains(&i) {
                    seen.push(i);
                    todo.push(&model.fns[i as usize].body);
                }
            }
        }
        if let Some(why) = bad {
            return Err(GenError::new(format!(
                "`on {}.address` of `{}` {why}: it must be a fn of the address and the model's input wires alone",
                self.spaces[&space].name, comp.name
            )));
        }
        Ok(Some(wires))
    }
}

/// What code reads and writes of a device model: its states, mems, output
/// ports and signals (by kind and index), and whether it reaches a bus.
#[derive(Default)]
struct Effects {
    reads: Vec<(u8, u32)>,
    writes: Vec<(u8, u32)>,
    bus: bool,
}

impl Gen<'_> {
    /// `e`, given the transaction's `space` parameter `known` (its local
    /// and value): Some(b) when it settles to `b`.
    fn space_cond(e: &hir::Expr, known: Option<(u32, i128)>, enums: &dyn Fn(DefId, u32) -> i128) -> Option<bool> {
        use hir::ExprKind as H;
        use machine_syntax::ast::BinaryOp as B;
        let (l, v) = known?;
        match &e.kind {
            H::Bool(b) => Some(*b),
            H::Binary(op @ (B::Eq | B::Ne), a, b) => {
                let side = |x: &hir::Expr, y: &hir::Expr| match (&x.kind, &y.kind) {
                    (H::Local(id), H::Variant(d, i)) if *id == l => Some(enums(*d, *i) == v),
                    _ => None,
                };
                let eq = side(a, b).or_else(|| side(b, a))?;
                Some(if matches!(op, B::Eq) { eq } else { !eq })
            }
            H::Binary(B::And, a, b) => match (Self::space_cond(a, known, enums), Self::space_cond(b, known, enums)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            H::Binary(B::Or, a, b) => match (Self::space_cond(a, known, enums), Self::space_cond(b, known, enums)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
            H::Unary(machine_syntax::ast::UnaryOp::Not, a) => Self::space_cond(a, known, enums).map(|b| !b),
            _ => None,
        }
    }

    /// Whether `b` always leaves the handler (it ends in a return or a
    /// decline, or an if both of whose branches do).
    fn ends(b: &hir::Block) -> bool {
        match b.stmts.last().map(|s| &s.kind) {
            Some(hir::StmtKind::Return(_) | hir::StmtKind::Decline) => true,
            Some(hir::StmtKind::If(_, t, Some(f))) => Self::ends(t) && Self::ends(&hir::Block { stmts: vec![(**f).clone()], span: t.span }),
            _ => false,
        }
    }

    /// The effects of `body` in `model` (through the model fns it calls),
    /// an `if` settled by the known `space` walked only where it goes.
    fn effects(&self, model: &hir::ModelBody, body: &hir::Block, known: Option<(u32, i128)>, out: &mut Effects, seen: &mut Vec<u32>) {
        let enums = |d: DefId, i: u32| self.enums[&d].variants[i as usize].1;
        let mut calls: Vec<u32> = Vec::new();
        for st in &body.stmts {
            if let hir::StmtKind::If(c, t, f) = &st.kind {
                match Self::space_cond(c, known, &enums) {
                    Some(true) => {
                        self.effects(model, t, known, out, seen);
                        // (A branch that ends the handler: what follows is
                        // not reached.)
                        if Self::ends(t) {
                            return;
                        }
                        continue;
                    }
                    Some(false) => {
                        if let Some(f) = f {
                            let b = hir::Block { stmts: vec![(**f).clone()], span: t.span };
                            self.effects(model, &b, known, out, seen);
                            if Self::ends(&b) {
                                return;
                            }
                        }
                        continue;
                    }
                    None => {}
                }
            }
            let (reads, writes, bus) = (&mut out.reads, &mut out.writes, &mut out.bus);
            hir::visit_stmt(
                st,
                &mut |s| match &s.kind {
                    hir::StmtKind::Assign(p, _) => {
                        let mut e = p;
                        loop {
                            match &e.kind {
                                hir::ExprKind::State(_, i) => break writes.push((0, *i)),
                                hir::ExprKind::ModelMem(_, i) => break writes.push((1, *i)),
                                hir::ExprKind::Port(_, i, _) => break writes.push((2, *i)),
                                hir::ExprKind::Field(b, _) | hir::ExprKind::Index(b, _) | hir::ExprKind::Slice(b, ..) | hir::ExprKind::TupleField(b, _) => e = b,
                                _ => break,
                            }
                        }
                    }
                    hir::StmtKind::Emit { port, .. } => writes.push((3, *port)),
                    _ => {}
                },
                &mut |x| match &x.kind {
                    hir::ExprKind::State(_, i) => reads.push((0, *i)),
                    hir::ExprKind::ModelMem(_, i) => reads.push((1, *i)),
                    hir::ExprKind::Port(_, i, _) => reads.push((2, *i)),
                    hir::ExprKind::SignalLevel(p, ..) => reads.push((3, *p)),
                    hir::ExprKind::BusCall(..) => *bus = true,
                    hir::ExprKind::ModelFnCall(i, _) => calls.push(*i),
                    _ => {}
                },
            );
        }
        for i in calls {
            if !seen.contains(&i) {
                seen.push(i);
                self.effects(model, &model.fns[i as usize].body, None, out, seen);
            }
        }
    }

    /// Flattening's proof: the bus calls `handler` makes (through the model
    /// fns it calls), with an interval for each argument (None: unknown),
    /// given intervals for some of its parameters (`known`, by position).
    /// A local's interval holds every value assigned to it on the paths
    /// taken; an `if` statement whose condition the intervals decide is
    /// walked only where it goes (and what follows a branch that returns,
    /// not at all); a model fn's value is every value it returns, its
    /// parameters every value passed. Additions and subtractions that
    /// cannot wrap, casts that fit, masks whose effect the interval decides,
    /// comparisons; anything else is unknown. None when it does not settle.
    #[allow(clippy::type_complexity)]
    fn flat_calls(&self, model: &hir::ModelBody, handler: &hir::Handler, known: &[(usize, (i128, i128))]) -> Option<Vec<(u32, DefId, Vec<Option<(i128, i128)>>)>> {
        use hir::ExprKind as H;
        use machine_syntax::ast::BinaryOp as B;
        use std::cell::RefCell;
        use std::collections::HashMap;
        // A value: Bot (nothing yet), an interval, or Top.
        #[derive(Clone, Copy, PartialEq, Debug)]
        enum V {
            Bot,
            I(i128, i128),
            Top,
        }
        fn join(a: V, b: V) -> V {
            match (a, b) {
                (V::Bot, x) | (x, V::Bot) => x,
                (V::I(a, b), V::I(c, d)) => V::I(a.min(c), b.max(d)),
                _ => V::Top,
            }
        }
        fn range(t: &Ty) -> Option<(i128, i128)> {
            match t {
                Ty::UInt(b) if *b < 64 => Some((0, (1i128 << b) - 1)),
                Ty::Bool => Some((0, 1)),
                _ => None,
            }
        }
        fn fit(v: V, t: &Ty) -> V {
            match (v, range(t)) {
                (V::I(a, b), Some((lo, hi))) if a >= lo && b <= hi => v,
                (V::I(..), Some(_)) => V::Top,
                (V::I(..), None) if matches!(t, Ty::Enum(_) | Ty::Const(_)) => v,
                (V::Bot, _) => V::Bot,
                _ => V::Top,
            }
        }
        fn b2(t: bool, f: bool) -> V {
            V::I(if f { 0 } else { 1 }, if t { 1 } else { 0 })
        }
        // A model fn's returned values: under its body, local `RET`.
        const RET: u32 = u32::MAX;
        let env: RefCell<HashMap<(usize, u32), V>> = RefCell::new(HashMap::new());
        for &(k, iv) in known {
            let l = *handler.params.get(k)?;
            env.borrow_mut().insert((0, l), V::I(iv.0, iv.1));
        }
        for (k, &l) in handler.params.iter().enumerate() {
            if !known.iter().any(|x| x.0 == k) {
                env.borrow_mut().insert((0, l), V::Top);
            }
        }
        let enums = |d: DefId, i: u32| self.enums[&d].variants[i as usize].1;
        fn tail(b: &hir::Block) -> Option<&hir::Expr> {
            match b.stmts.last().map(|s| &s.kind) {
                Some(hir::StmtKind::Expr(e)) => Some(e),
                _ => None,
            }
        }
        fn eval(e: &hir::Expr, body: usize, env: &HashMap<(usize, u32), V>, enums: &dyn Fn(DefId, u32) -> i128) -> V {
            let ev = |x: &hir::Expr| eval(x, body, env, enums);
            let v = match &e.kind {
                H::Int(v) => V::I(*v, *v),
                H::Bool(b) => V::I(*b as i128, *b as i128),
                H::Variant(d, i) => {
                    let x = enums(*d, *i);
                    V::I(x, x)
                }
                H::Local(l) => env.get(&(body, *l)).copied().unwrap_or(V::Bot),
                H::Cast(x) => return fit(ev(x), &e.ty),
                H::Ternary(c, a, b) => match ev(c) {
                    V::I(1, 1) => ev(a),
                    V::I(0, 0) => ev(b),
                    _ => join(ev(a), ev(b)),
                },
                H::If(c, t, f) => {
                    let tv = tail(t).map(&ev).unwrap_or(V::Top);
                    let fv = f.as_ref().map(|f| ev(f)).unwrap_or(V::Top);
                    match ev(c) {
                        V::I(1, 1) => tv,
                        V::I(0, 0) => fv,
                        _ => join(tv, fv),
                    }
                }
                H::Block(b) => tail(b).map(&ev).unwrap_or(V::Top),
                H::ModelFnCall(i, _) => env.get(&(1 + *i as usize, RET)).copied().unwrap_or(V::Bot),
                H::Unary(machine_syntax::ast::UnaryOp::Not, x) if matches!(e.ty, Ty::Bool) => match ev(x) {
                    V::I(0, 0) => V::I(1, 1),
                    V::I(1, 1) => V::I(0, 0),
                    V::Bot => V::Bot,
                    _ => V::I(0, 1),
                },
                H::Binary(op, a, b) => match (ev(a), ev(b)) {
                    (V::Bot, _) | (_, V::Bot) => V::Bot,
                    (V::I(a, b), V::I(c, d)) => match op {
                        B::Add => V::I(a + c, b + d),
                        B::Sub => V::I(a - d, b - c),
                        B::BitAnd if c == d && c >= 0 && a >= 0 => {
                            // The bits the mask clears: none set anywhere in
                            // the interval (the bits above where its ends
                            // differ are its ends'): it changes nothing.
                            let clear = range(&e.ty).map(|r| r.1 & !c).unwrap_or(0);
                            let common = !((1i128 << (128 - ((a ^ b) as u128).leading_zeros())) - 1);
                            let w = range(&e.ty).map(|r| r.1).unwrap_or(-1);
                            if clear & common == clear && a & clear == 0 {
                                V::I(a, b)
                            } else if w > 0 && (w & !c).count_ones() == (w & !c).trailing_ones() {
                                // A mask of high bits: monotone.
                                V::I(a & c, b & c)
                            } else {
                                V::I(0, c.min(b))
                            }
                        }
                        B::Eq if a == b && c == d => b2(a == c, a != c),
                        B::Eq => b2(a <= d && c <= b, true),
                        B::Ne => match (a == b && c == d, a == c) {
                            (true, eq) => b2(!eq, eq),
                            _ => b2(true, !(a > d || c > b) || true),
                        },
                        B::Lt => b2(a < d, b >= c),
                        B::Le => b2(a <= d, b > c),
                        B::Gt => b2(b > c, a <= d),
                        B::Ge => b2(b >= c, a < d),
                        B::And => b2(b == 1 && d == 1, a == 0 || c == 0),
                        B::Or => b2(b == 1 || d == 1, a == 0 && c == 0),
                        _ => V::Top,
                    },
                    _ => V::Top,
                },
                _ => V::Top,
            };
            match v {
                V::I(..) => fit(v, &e.ty),
                x => x,
            }
        }
        let calls: RefCell<Vec<(u32, DefId, Vec<Option<(i128, i128)>>)>> = RefCell::new(Vec::new());
        let set = |key: (usize, u32), v: V, changed: &mut bool| {
            let mut env = env.borrow_mut();
            let old = env.get(&key).copied().unwrap_or(V::Bot);
            let new = join(old, v);
            if new != old {
                env.insert(key, new);
                *changed = true;
            }
        };
        // A statement outside the `if`s walked below, and the expressions
        // within: locals, fn parameters, bus calls.
        let plain = |body: usize, st: &hir::Stmt, record: bool, ch: &RefCell<bool>| {
            hir::visit_stmt(
                st,
                &mut |st| {
                    let mut c = ch.borrow_mut();
                    match &st.kind {
                        hir::StmtKind::Let(t, v) => {
                            let val = v.as_ref().map(|v| eval(v, body, &env.borrow(), &enums)).unwrap_or(V::Bot);
                            match t {
                                hir::LetTarget::Local(l) => set((body, *l), val, &mut c),
                                _ => {
                                    let mut stack = vec![t];
                                    while let Some(t) = stack.pop() {
                                        match t {
                                            hir::LetTarget::Local(l) => set((body, *l), V::Top, &mut c),
                                            hir::LetTarget::Tuple(ts) => stack.extend(ts.iter()),
                                            hir::LetTarget::Discard => {}
                                        }
                                    }
                                }
                            }
                        }
                        hir::StmtKind::Assign(p, v) => {
                            if let H::Local(l) = &p.kind {
                                let x = eval(v, body, &env.borrow(), &enums);
                                set((body, *l), x, &mut c);
                            }
                        }
                        hir::StmtKind::For(l, lo, hi, _) => set((body, *l), V::I(*lo, (*hi - 1).max(*lo)), &mut c),
                        hir::StmtKind::Return(Some(e)) => {
                            let x = eval(e, body, &env.borrow(), &enums);
                            set((body, RET), x, &mut c);
                        }
                        _ => {}
                    }
                },
                &mut |x| match &x.kind {
                    H::ModelFnCall(i, args) => {
                        let f = &model.fns[*i as usize];
                        let mut c = ch.borrow_mut();
                        for (a, &l) in args.iter().zip(&f.params) {
                            let v = eval(a, body, &env.borrow(), &enums);
                            set((1 + *i as usize, l), v, &mut c);
                        }
                    }
                    H::BusCall(port, t, args) if record => {
                        let vs = args
                            .iter()
                            .map(|a| match eval(a, body, &env.borrow(), &enums) {
                                V::I(a, b) => Some((a, b)),
                                _ => None,
                            })
                            .collect();
                        calls.borrow_mut().push((*port, *t, vs));
                    }
                    _ => {}
                },
            );
        };
        // A block's statements, an `if` whose condition settles walked only
        // where it goes; whether the block always leaves (a return).
        fn walk(b: &hir::Block, body: usize, record: bool, ch: &RefCell<bool>, plain: &dyn Fn(usize, &hir::Stmt, bool, &RefCell<bool>), cond: &dyn Fn(&hir::Expr, usize) -> V) -> bool {
            for st in &b.stmts {
                match &st.kind {
                    hir::StmtKind::If(c, t, f) => {
                        // (The condition's own calls.)
                        plain(body, &hir::Stmt { kind: hir::StmtKind::Expr(c.clone()), span: st.span }, record, ch);
                        let fb = f.as_ref().map(|f| hir::Block { stmts: vec![(**f).clone()], span: t.span });
                        let ends = match cond(c, body) {
                            V::I(1, 1) => walk(t, body, record, ch, plain, cond),
                            V::I(0, 0) => fb.as_ref().is_some_and(|f| walk(f, body, record, ch, plain, cond)),
                            _ => {
                                let a = walk(t, body, record, ch, plain, cond);
                                let b = fb.as_ref().is_some_and(|f| walk(f, body, record, ch, plain, cond));
                                a && b
                            }
                        };
                        if ends {
                            return true;
                        }
                    }
                    hir::StmtKind::Return(_) | hir::StmtKind::Decline => {
                        plain(body, st, record, ch);
                        return true;
                    }
                    _ => plain(body, st, record, ch),
                }
            }
            false
        }
        let cond = |c: &hir::Expr, body: usize| eval(c, body, &env.borrow(), &enums);
        // The fns the handler reaches.
        let callees = |b: &hir::Block| {
            let mut v = Vec::new();
            hir::visit_block(b, &mut |_| {}, &mut |x| {
                if let H::ModelFnCall(i, _) = &x.kind {
                    v.push(*i);
                }
            });
            v
        };
        let mut fns: Vec<u32> = Vec::new();
        let mut todo = callees(&handler.body);
        while let Some(i) = todo.pop() {
            if !fns.contains(&i) {
                fns.push(i);
                todo.extend(callees(&model.fns[i as usize].body));
            }
        }
        let pass = |record: bool| -> bool {
            let ch = RefCell::new(false);
            walk(&handler.body, 0, record, &ch, &plain, &cond);
            for &i in &fns {
                walk(&model.fns[i as usize].body, 1 + i as usize, record, &ch, &plain, &cond);
            }
            ch.into_inner()
        };
        let mut settled = false;
        for _ in 0..32 {
            if !pass(false) {
                settled = true;
                break;
            }
        }
        if !settled {
            return None;
        }
        pass(true);
        Some(calls.into_inner())
    }

    /// Whether `handler`, in the space `known` gives, writes nothing the
    /// device's ticks read (so, the device caught up first, its deadline
    /// stands after it).
    fn writes_nothing_ticks_read(&self, model: &hir::ModelBody, handler: &hir::Handler, known: Option<(u32, i128)>) -> bool {
        let mut tick = Effects::default();
        let mut seen = Vec::new();
        for h in model.handlers.iter().filter(|h| matches!(h.kind, HandlerKind::Tick { .. })) {
            self.effects(model, &h.body, None, &mut tick, &mut seen);
        }
        let mut acc = Effects::default();
        let mut seen = Vec::new();
        self.effects(model, &handler.body, known, &mut acc, &mut seen);
        !acc.writes.iter().any(|c| tick.reads.contains(c))
    }

    /// Whether an access answered by `handler` (of a device whose ticks are
    /// `model`'s), in the space `known` gives, may skip catching the device
    /// up (lazy catch-up): the device's ticks reach no bus, and the handler
    /// reads nothing they write and writes nothing they read, so the ticks
    /// it skips come out the same after it.
    fn lazy_access(&self, model: &hir::ModelBody, handler: &hir::Handler, known: Option<(u32, i128)>) -> bool {
        let mut tick = Effects::default();
        let mut seen = Vec::new();
        for h in model.handlers.iter().filter(|h| matches!(h.kind, HandlerKind::Tick { .. })) {
            self.effects(model, &h.body, None, &mut tick, &mut seen);
        }
        if tick.bus {
            return false;
        }
        let mut acc = Effects::default();
        let mut seen = Vec::new();
        self.effects(model, &handler.body, known, &mut acc, &mut seen);
        // (`devices: lazy`: writes to what the ticks read allowed where it
        // is `mem` alone.)
        let ok = !acc.reads.iter().any(|c| tick.writes.contains(c)) && !acc.writes.iter().any(|c| tick.reads.contains(c) && !(self.devices_lazy && c.0 == 1));
        if std::env::var_os("MACHINE_GEN_LAZYDEBUG").is_some() {
            let name = |c: &(u8, u32)| match c.0 { 0 => model.states[c.1 as usize].name.clone(), 1 => format!("mem {}", model.mems[c.1 as usize].name), 2 => format!("port {}", c.1), _ => format!("signal {}", c.1) };
            let mut rw: Vec<String> = acc.reads.iter().filter(|c| tick.writes.contains(c)).map(name).collect();
            rw.sort(); rw.dedup();
            let mut wr: Vec<String> = acc.writes.iter().filter(|c| tick.reads.contains(c)).map(name).collect();
            wr.sort(); wr.dedup();
            eprintln!("lazy {:?} {:?}: reads what ticks write {:?}; writes what ticks read {:?} -> {ok}", known, handler.kind, rw, wr);
        }
        ok
    }
}
