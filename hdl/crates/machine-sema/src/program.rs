//! Modules, items and scopes: the first pass over a set of parsed files.
//!
//! A module is one source file, named by its file stem. Every top-level
//! declaration becomes an item with a [`DefId`]; module scopes map names to
//! items, and `use` declarations add imports. An `isa` and a `bus` are also
//! namespaces: their nested declarations are items too, visible by bare name
//! inside and as `Ns::Name` outside. No bodies are examined here.

use std::collections::HashMap;
use std::path::Path;

use machine_syntax::ast::{self, BusItem, Decl, IsaItem};
use machine_syntax::diagnostics::{Diagnostic, Diagnostics};
use machine_syntax::span::Span;
use machine_syntax::{parse, SourceFile};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefId(pub u32);

pub type ModuleId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Enum,
    Bundle,
    Union,
    Const,
    Unit,
    Component,
    Bus,
    Isa,
    System,
    Test,
    Vectors,
    Timing,
    Conformance,
    // Nested in an `isa`:
    /// `mode Name : u1 { ... }`: an enum that is also the isa's `mode`
    /// register.
    Mode,
    Space,
    Register,
    Fault,
    Fn,
    Operand,
    OperandKind,
    Instruction,
    Latch,
    // Nested in a `bus`:
    Transaction,
    Signal,
}

impl ItemKind {
    pub fn describe(self) -> &'static str {
        match self {
            ItemKind::Enum => "enum",
            ItemKind::Bundle => "bundle",
            ItemKind::Union => "union",
            ItemKind::Const => "const",
            ItemKind::Unit => "unit",
            ItemKind::Component => "component",
            ItemKind::Bus => "bus",
            ItemKind::Isa => "isa",
            ItemKind::System => "system",
            ItemKind::Test => "test",
            ItemKind::Vectors => "vectors",
            ItemKind::Timing => "timing",
            ItemKind::Conformance => "conformance",
            ItemKind::Mode => "mode",
            ItemKind::Space => "address space",
            ItemKind::Register => "register",
            ItemKind::Fault => "fault",
            ItemKind::Fn => "function",
            ItemKind::Operand => "operand",
            ItemKind::OperandKind => "operand kind",
            ItemKind::Instruction => "instruction",
            ItemKind::Latch => "latch",
            ItemKind::Transaction => "transaction",
            ItemKind::Signal => "signal",
        }
    }

    /// Items usable as types.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            ItemKind::Enum
                | ItemKind::Bundle
                | ItemKind::Union
                | ItemKind::Mode
                | ItemKind::Operand
        )
    }

    /// Enum-like items (`enum` and `mode`).
    pub fn is_enum(self) -> bool {
        matches!(self, ItemKind::Enum | ItemKind::Mode)
    }
}

/// Where an item's syntax lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemDecl {
    /// Index into the module's `ast.decls`.
    Top(usize),
    /// Index into the `items` of the enclosing `isa` declaration.
    Isa { isa: DefId, index: usize },
    /// Index into the `items` of the enclosing `bus` declaration.
    Bus { bus: DefId, index: usize },
}

#[derive(Clone, Debug)]
pub struct Item {
    pub module: ModuleId,
    pub decl: ItemDecl,
    pub name: String,
    pub kind: ItemKind,
    pub span: Span,
}

/// What a name inside a namespace (isa or bus) scope denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeEntry {
    Item(DefId),
    /// A register field, visible by bare name (`AL`) and as `AX.AL`.
    RegField {
        reg: DefId,
        index: u32,
    },
    /// A register view, visible as `FLAGS.arith` (and by bare name).
    RegView {
        reg: DefId,
        index: u32,
    },
    /// The isa's `mode` register.
    Mode(DefId),
}

pub struct Module {
    pub name: String,
    pub file: SourceFile,
    pub ast: ast::File,
    /// Items declared in this module.
    pub scope: HashMap<String, DefId>,
    /// Items imported with `use`.
    pub imports: HashMap<String, DefId>,
    /// The modules of the isas this module's isas extend: what the base's
    /// items name from their own module is found there (SPEC 11.0b).
    pub inherit: Vec<ModuleId>,
}

pub struct Program {
    pub modules: Vec<Module>,
    /// The prelude module, seen by every module (section 11.2c).
    pub prelude: Option<ModuleId>,
    pub items: Vec<Item>,
    /// Scope of each namespace item (`isa` or `bus`).
    pub ns_scopes: HashMap<DefId, HashMap<String, ScopeEntry>>,
}

fn isa_item_meta(item: &IsaItem) -> Option<(String, ItemKind, Span)> {
    Some(match item {
        IsaItem::Space(d) => (d.name.name.clone(), ItemKind::Space, d.name.span),
        IsaItem::Register(d) => (d.name.name.clone(), ItemKind::Register, d.name.span),
        IsaItem::Mode(d) => (d.name.name.clone(), ItemKind::Mode, d.name.span),
        IsaItem::Fault(d) => (d.name.name.clone(), ItemKind::Fault, d.name.span),
        IsaItem::Fn(d) => (d.name.name.clone(), ItemKind::Fn, d.name.span),
        IsaItem::Operand(d) => (d.name.name.clone(), ItemKind::Operand, d.name.span),
        IsaItem::OperandKind(d) => (d.name.name.clone(), ItemKind::OperandKind, d.name.span),
        IsaItem::Instruction(d) => (d.name.name.clone(), ItemKind::Instruction, d.name.span),
        IsaItem::Enum(d) => (d.name.name.clone(), ItemKind::Enum, d.name.span),
        IsaItem::Bundle(d) => (d.name.name.clone(), ItemKind::Bundle, d.name.span),
        IsaItem::Const(d) => (d.name.name.clone(), ItemKind::Const, d.name.span),
        IsaItem::Latch(d) => (d.name.name.clone(), ItemKind::Latch, d.name.span),
        IsaItem::Istream(_) => return None,
    })
}

/// `isa I486: I386 { ... }` (SPEC 11.0b): each extending isa's items
/// become its base's and its own together, before anything is collected,
/// so that it is an isa like any other from here on. A `register` with no
/// type adds its fields and views to the base's; an `override` item
/// stands in place of the base's of its name (all of a family's
/// instances); the rest is added (a name the base has, with no
/// `override`, is then defined twice, and reported as that).
fn extend_isas(modules: &mut [Module], diagnostics: &mut [Diagnostics]) {
    let by_name: HashMap<String, ModuleId> = modules.iter().enumerate().map(|(i, m)| (m.name.clone(), i)).collect();
    // (Where an isa named `base` is, for module `m`: its own, or one it
    // has a `use` of.)
    let find = |modules: &[Module], m: ModuleId, base: &str| -> Option<(ModuleId, usize)> {
        let at = |mm: ModuleId| modules[mm].ast.decls.iter().position(|d| matches!(d, Decl::Isa(i) if i.name.name == base)).map(|i| (mm, i));
        at(m).or_else(|| {
            modules[m].ast.decls.iter().find_map(|d| match d {
                Decl::Use(u) => u.path.segments.first().and_then(|s| by_name.get(&s.name)).and_then(|&mm| at(mm)),
                _ => None,
            })
        })
    };
    loop {
        // One whose base extends nothing (any more).
        let mut next = None;
        let mut waiting = None;
        'find: for m in 0..modules.len() {
            for (i, d) in modules[m].ast.decls.iter().enumerate() {
                let Decl::Isa(isa) = d else { continue };
                let Some(base) = &isa.base else { continue };
                match find(modules, m, &base.name) {
                    None => {
                        diagnostics[m].push(Diagnostic::error("E1002", base.span, format!("no isa `{}` here or among the modules this one uses", base.name)));
                        next = Some((m, i, None));
                        break 'find;
                    }
                    Some((bm, bi)) => {
                        let Decl::Isa(b) = &modules[bm].ast.decls[bi] else { unreachable!() };
                        if b.base.is_none() {
                            next = Some((m, i, Some((bm, bi))));
                            break 'find;
                        }
                        waiting = Some((m, i));
                    }
                }
            }
        }
        let Some((m, i, base)) = next else {
            // (What is left extends in a circle.)
            if let Some((m, i)) = waiting {
                let Decl::Isa(isa) = &mut modules[m].ast.decls[i] else { unreachable!() };
                let b = isa.base.take().expect("an extending isa");
                diagnostics[m].push(Diagnostic::error("E1013", b.span, format!("isa `{}` extends itself, by way of `{}`", isa.name.name, b.name)));
                continue;
            }
            return;
        };
        let inherited: Vec<IsaItem> = match base {
            Some((bm, bi)) => {
                if bm != m && !modules[m].inherit.contains(&bm) {
                    let more: Vec<ModuleId> = std::iter::once(bm).chain(modules[bm].inherit.iter().copied()).collect();
                    for x in more {
                        if x != m && !modules[m].inherit.contains(&x) {
                            modules[m].inherit.push(x);
                        }
                    }
                }
                let Decl::Isa(b) = &modules[bm].ast.decls[bi] else { unreachable!() };
                b.items.clone()
            }
            None => Vec::new(),
        };
        let Decl::Isa(isa) = &mut modules[m].ast.decls[i] else { unreachable!() };
        let base_name = isa.base.as_ref().map(|b| b.name.clone()).unwrap_or_default();
        isa.base = None;
        let (overrides, extends) = (std::mem::take(&mut isa.overrides), std::mem::take(&mut isa.extends));
        let own = std::mem::replace(&mut isa.items, inherited);
        // (An overriding family: its first instance takes the place, the
        // others follow it.)
        let mut placed: Vec<(String, ItemKind)> = Vec::new();
        for (j, item) in own.into_iter().enumerate() {
            let key = match &item {
                IsaItem::Istream(_) => None,
                other => isa_item_meta(other).map(|(n, k, s)| ((n, k), s)),
            };
            if extends.contains(&j) {
                let IsaItem::Register(r) = item else { unreachable!() };
                match isa.items.iter_mut().find_map(|x| match x {
                    IsaItem::Register(b) if b.name.name == r.name.name => Some(b),
                    _ => None,
                }) {
                    Some(b) => {
                        b.fields.extend(r.fields);
                        b.views.extend(r.views);
                    }
                    None => diagnostics[m].push(Diagnostic::error("E1002", r.name.span, format!("the isa this one extends has no register `{}` to add fields to", r.name.name))),
                }
                continue;
            }
            if !overrides.contains(&j) {
                isa.items.push(item);
                continue;
            }
            // (The instruction stream: one, the extending isa's if it says
            // one.)
            let Some((key, span)) = key else {
                isa.items.retain(|x| !matches!(x, IsaItem::Istream(_)));
                isa.items.push(item);
                continue;
            };
            let same = |x: &IsaItem| isa_item_meta(x).is_some_and(|(n, k, _)| (n, k) == key);
            if placed.contains(&key) {
                let at = isa.items.iter().rposition(same).expect("the item put there");
                isa.items.insert(at + 1, item);
                continue;
            }
            match isa.items.iter().position(same) {
                Some(at) => {
                    let old = std::mem::replace(&mut isa.items[at], item);
                    let mut n = 0;
                    isa.items.retain(|x| {
                        n += 1;
                        n - 1 == at || !same(x)
                    });
                    // (An overridden fn stays, as `BASE_NAME` by the
                    // isa extended: what stands in its place may call
                    // it. What it in turn stood in place of keeps the
                    // name it has, by the isa before, which its body
                    // calls it by.)
                    if let IsaItem::Fn(mut f) = old {
                        f.name.name = format!("{base_name}_{}", f.name.name);
                        let at = isa.items.iter().position(same).expect("the item put there");
                        isa.items.insert(at + 1, IsaItem::Fn(f));
                    }
                    placed.push(key);
                }
                None => {
                    diagnostics[m].push(Diagnostic::error("E1002", span, format!("`override`, and the isa this one extends has no such `{}`", key.0)));
                    isa.items.push(item);
                }
            }
        }
    }
}

/// Bus items that become named items (wires, roles, clock and params are
/// structural and live in the bus's own info).
fn bus_item_meta(item: &BusItem) -> Option<(String, ItemKind, Span)> {
    match item {
        BusItem::Enum(d) => Some((d.name.name.clone(), ItemKind::Enum, d.name.span)),
        BusItem::Transaction(d) => Some((d.name.name.clone(), ItemKind::Transaction, d.name.span)),
        BusItem::Signal(d) => Some((d.name.name.clone(), ItemKind::Signal, d.name.span)),
        _ => None,
    }
}

/// Insert a name into a namespace scope, reporting duplicates.
#[allow(clippy::too_many_arguments)]
fn define(
    scope: &mut HashMap<String, ScopeEntry>,
    ns_kind: &str,
    ns_name: &str,
    name: &str,
    entry: ScopeEntry,
    span: Span,
    items: &[Item],
    diags: &mut Diagnostics,
) {
    if let Some(prev) = scope.insert(name.to_string(), entry) {
        let mut d = Diagnostic::error(
            "E1001",
            span,
            format!("`{name}` is defined more than once in {ns_kind} `{ns_name}`"),
        );
        if let ScopeEntry::Item(p) = prev {
            d = d.with_label(items[p.0 as usize].span, "first definition here");
        }
        diags.push(d);
    }
}

impl Program {
    /// Parse the files, collect items and resolve imports. Returns the
    /// program and one diagnostics sink per module (parse diagnostics
    /// included).
    pub fn collect(files: Vec<SourceFile>) -> (Program, Vec<Diagnostics>) {
        let mut modules = Vec::new();
        let mut diagnostics = Vec::new();
        let mut items: Vec<Item> = Vec::new();
        let mut ns_scopes: HashMap<DefId, HashMap<String, ScopeEntry>> = HashMap::new();

        for file in files {
            let parsed = parse(&file.text);
            let name = module_name(&file.name);
            diagnostics.push(parsed.diagnostics);
            modules.push(Module {
                name,
                file,
                ast: parsed.file,
                scope: HashMap::new(),
                imports: HashMap::new(),
                inherit: Vec::new(),
            });
        }

        extend_isas(&mut modules, &mut diagnostics);

        // Pass 1: items and scopes.
        for m in 0..modules.len() {
            let mut module_scope: HashMap<String, DefId> = HashMap::new();
            let decls = &modules[m].ast.decls;
            for (i, decl) in decls.iter().enumerate() {
                let (name, kind, span) = match decl {
                    Decl::Enum(d) => (d.name.name.clone(), ItemKind::Enum, d.name.span),
                    Decl::Bundle(d) => (d.name.name.clone(), ItemKind::Bundle, d.name.span),
                    Decl::Union(d) => (d.name.name.clone(), ItemKind::Union, d.name.span),
                    Decl::Const(d) => (d.name.name.clone(), ItemKind::Const, d.name.span),
                    Decl::Unit(d) => (d.name.name.clone(), ItemKind::Unit, d.name.span),
                    Decl::Component(d) => (d.name.name.clone(), ItemKind::Component, d.name.span),
                    Decl::Bus(d) => (d.name.name.clone(), ItemKind::Bus, d.name.span),
                    Decl::Isa(d) => (d.name.name.clone(), ItemKind::Isa, d.name.span),
                    Decl::System(d) => (d.name.name.clone(), ItemKind::System, d.name.span),
                    Decl::Test(d) => (
                        format!("test {:?}", d.name.value),
                        ItemKind::Test,
                        d.name.span,
                    ),
                    Decl::Vectors(d) => (
                        format!("{:?}", d.glob.value),
                        ItemKind::Vectors,
                        d.glob.span,
                    ),
                    Decl::Timing(d) => (
                        format!(
                            "{} on {}",
                            if d.schedules { "schedules" } else { "timing" },
                            d.target.dotted()
                        ),
                        ItemKind::Timing,
                        d.target.span,
                    ),
                    Decl::Conformance(d) => {
                        (d.target.dotted(), ItemKind::Conformance, d.target.span)
                    }
                    Decl::Use(_) | Decl::Error(_) => continue,
                };
                let id = DefId(items.len() as u32);
                items.push(Item {
                    module: m,
                    decl: ItemDecl::Top(i),
                    name: name.clone(),
                    kind,
                    span,
                });
                // Tests, vectors and conformance blocks are anonymous; they
                // are items but not names.
                if !matches!(
                    kind,
                    ItemKind::Test | ItemKind::Vectors | ItemKind::Conformance
                ) {
                    if let Some(prev) = module_scope.insert(name.clone(), id) {
                        let prev_span = items[prev.0 as usize].span;
                        diagnostics[m].push(
                            Diagnostic::error(
                                "E1001",
                                span,
                                format!("`{name}` is defined more than once in this module"),
                            )
                            .with_label(prev_span, "first definition here"),
                        );
                    }
                }

                // Nested isa items.
                if let Decl::Isa(isa) = decl {
                    let mut scope: HashMap<String, ScopeEntry> = HashMap::new();
                    for (j, item) in isa.items.iter().enumerate() {
                        let Some((iname, ikind, ispan)) = isa_item_meta(item) else {
                            continue;
                        };
                        let nested_id = DefId(items.len() as u32);
                        items.push(Item {
                            module: m,
                            decl: ItemDecl::Isa { isa: id, index: j },
                            name: iname.clone(),
                            kind: ikind,
                            span: ispan,
                        });
                        define(
                            &mut scope,
                            "isa",
                            &isa.name.name,
                            &iname,
                            ScopeEntry::Item(nested_id),
                            ispan,
                            &items,
                            &mut diagnostics[m],
                        );
                        match item {
                            IsaItem::Register(r) => {
                                for (fi, f) in r.fields.iter().enumerate() {
                                    let e = ScopeEntry::RegField {
                                        reg: nested_id,
                                        index: fi as u32,
                                    };
                                    define(
                                        &mut scope,
                                        "isa",
                                        &isa.name.name,
                                        &f.name.name,
                                        e,
                                        f.name.span,
                                        &items,
                                        &mut diagnostics[m],
                                    );
                                }
                                for (vi, v) in r.views.iter().enumerate() {
                                    let e = ScopeEntry::RegView {
                                        reg: nested_id,
                                        index: vi as u32,
                                    };
                                    define(
                                        &mut scope,
                                        "isa",
                                        &isa.name.name,
                                        &v.name.name,
                                        e,
                                        v.name.span,
                                        &items,
                                        &mut diagnostics[m],
                                    );
                                }
                            }
                            IsaItem::Mode(md) => {
                                define(
                                    &mut scope,
                                    "isa",
                                    &isa.name.name,
                                    "mode",
                                    ScopeEntry::Mode(id),
                                    md.name.span,
                                    &items,
                                    &mut diagnostics[m],
                                );
                            }
                            _ => {}
                        }
                    }
                    ns_scopes.insert(id, scope);
                }

                // Nested bus items.
                if let Decl::Bus(bus) = decl {
                    let mut scope: HashMap<String, ScopeEntry> = HashMap::new();
                    for (j, item) in bus.items.iter().enumerate() {
                        let Some((iname, ikind, ispan)) = bus_item_meta(item) else {
                            continue;
                        };
                        let nested_id = DefId(items.len() as u32);
                        items.push(Item {
                            module: m,
                            decl: ItemDecl::Bus { bus: id, index: j },
                            name: iname.clone(),
                            kind: ikind,
                            span: ispan,
                        });
                        define(
                            &mut scope,
                            "bus",
                            &bus.name.name,
                            &iname,
                            ScopeEntry::Item(nested_id),
                            ispan,
                            &items,
                            &mut diagnostics[m],
                        );
                    }
                    ns_scopes.insert(id, scope);
                }
            }
            modules[m].scope = module_scope;
        }

        // Pass 2: imports.
        let by_name: HashMap<String, ModuleId> = modules
            .iter()
            .enumerate()
            .map(|(i, m)| (m.name.clone(), i))
            .collect();
        for m in 0..modules.len() {
            let mut imports: Vec<(String, DefId, Span)> = Vec::new();
            for decl in &modules[m].ast.decls {
                let Decl::Use(u) = decl else { continue };
                let (module_path, single) = if u.items.is_empty() {
                    // `use a::b::Item;` → module `a::b`, item `Item`.
                    let n = u.path.segments.len();
                    if n < 2 {
                        diagnostics[m].push(Diagnostic::error(
                            "E1002",
                            u.span,
                            "`use` needs a module and an item: `use alu::AluOp;` or `use alu::{A, B};`",
                        ));
                        continue;
                    }
                    (&u.path.segments[..n - 1], Some(&u.path.segments[n - 1]))
                } else {
                    (&u.path.segments[..], None)
                };
                if module_path.len() != 1 {
                    diagnostics[m].push(Diagnostic::error(
                        "E1002",
                        u.path.span,
                        "nested module paths are not supported; a module is one file named by its stem",
                    ));
                    continue;
                }
                let mod_name = &module_path[0].name;
                let Some(&target) = by_name.get(mod_name) else {
                    diagnostics[m].push(
                        Diagnostic::error("E1002", module_path[0].span, format!("unknown module `{mod_name}`"))
                            .with_note(format!("modules are files; `{mod_name}.machine` was not among the files being checked")),
                    );
                    continue;
                };
                if target == m {
                    diagnostics[m].push(Diagnostic::error(
                        "E1002",
                        u.span,
                        "a module cannot import itself",
                    ));
                    continue;
                }
                let wanted: Vec<&ast::Ident> = match single {
                    Some(s) => vec![s],
                    None => u.items.iter().collect(),
                };
                for ident in wanted {
                    match modules[target].scope.get(&ident.name) {
                        Some(&def) => imports.push((ident.name.clone(), def, ident.span)),
                        None => diagnostics[m].push(Diagnostic::error(
                            "E1002",
                            ident.span,
                            format!("module `{mod_name}` has no item `{}`", ident.name),
                        )),
                    }
                }
            }
            for (name, def, span) in imports {
                if let Some(&local) = modules[m].scope.get(&name) {
                    let local_span = items[local.0 as usize].span;
                    diagnostics[m].push(
                        Diagnostic::error(
                            "E1001",
                            span,
                            format!("import `{name}` conflicts with a definition in this module"),
                        )
                        .with_label(local_span, "defined here"),
                    );
                    continue;
                }
                modules[m].imports.insert(name, def);
            }
        }

        // What an extending isa's module names otherwise than its base's
        // module does would change what the base's items mean.
        for m in 0..modules.len() {
            for &b in &modules[m].inherit.clone() {
                let mut clashes: Vec<(String, DefId)> = Vec::new();
                for (name, def) in modules[m].scope.iter().chain(modules[m].imports.iter()) {
                    let theirs = modules[b].scope.get(name).or_else(|| modules[b].imports.get(name));
                    if theirs.is_some_and(|t| t != def) {
                        clashes.push((name.clone(), *def));
                    }
                }
                clashes.sort();
                for (name, def) in clashes {
                    diagnostics[m].push(Diagnostic::error(
                        "E1001",
                        items[def.0 as usize].span,
                        format!("`{name}` is something else in module `{}`, whose isa an isa here extends: its items would mean another thing", modules[b].name),
                    ));
                }
            }
        }

        let prelude = modules.iter().position(|m| m.file.name == PRELUDE_NAME);
        (
            Program {
                modules,
                prelude,
                items,
                ns_scopes,
            },
            diagnostics,
        )
    }

    pub fn item(&self, id: DefId) -> &Item {
        &self.items[id.0 as usize]
    }

    /// The enclosing `isa` of a nested item.
    pub fn parent_isa(&self, id: DefId) -> Option<DefId> {
        match self.item(id).decl {
            ItemDecl::Isa { isa, .. } => Some(isa),
            _ => None,
        }
    }

    /// The enclosing `bus` of a nested item.
    pub fn parent_bus(&self, id: DefId) -> Option<DefId> {
        match self.item(id).decl {
            ItemDecl::Bus { bus, .. } => Some(bus),
            _ => None,
        }
    }

    /// The top-level declaration of an item. Panics for nested items; use
    /// the typed accessors for those.
    pub fn decl(&self, id: DefId) -> &Decl {
        let item = self.item(id);
        match item.decl {
            ItemDecl::Top(i) => &self.modules[item.module].ast.decls[i],
            _ => panic!("item `{}` is nested in a namespace", item.name),
        }
    }

    pub fn isa_decl(&self, id: DefId) -> &ast::IsaDecl {
        match self.decl(id) {
            Decl::Isa(d) => d,
            _ => panic!("not an isa"),
        }
    }

    pub fn bus_decl(&self, id: DefId) -> &ast::BusDecl {
        match self.decl(id) {
            Decl::Bus(d) => d,
            _ => panic!("not a bus"),
        }
    }

    pub fn system_decl(&self, id: DefId) -> &ast::SystemDecl {
        match self.decl(id) {
            Decl::System(d) => d,
            _ => panic!("not a system"),
        }
    }

    pub fn component_decl(&self, id: DefId) -> &ast::ComponentDecl {
        match self.decl(id) {
            Decl::Component(d) => d,
            _ => panic!("not a component"),
        }
    }

    /// The syntax of a nested isa item.
    pub fn isa_item(&self, id: DefId) -> Option<&IsaItem> {
        match self.item(id).decl {
            ItemDecl::Isa { isa, index } => Some(&self.isa_decl(isa).items[index]),
            _ => None,
        }
    }

    /// The syntax of a nested bus item.
    pub fn bus_item(&self, id: DefId) -> Option<&BusItem> {
        match self.item(id).decl {
            ItemDecl::Bus { bus, index } => Some(&self.bus_decl(bus).items[index]),
            _ => None,
        }
    }

    pub fn enum_decl(&self, id: DefId) -> &ast::EnumDecl {
        match self.item(id).decl {
            ItemDecl::Top(_) => match self.decl(id) {
                Decl::Enum(d) => d,
                _ => panic!("not an enum"),
            },
            ItemDecl::Isa { .. } => match self.isa_item(id).unwrap() {
                IsaItem::Enum(d) | IsaItem::Mode(d) => d,
                _ => panic!("not an enum"),
            },
            ItemDecl::Bus { .. } => match self.bus_item(id).unwrap() {
                BusItem::Enum(d) => d,
                _ => panic!("not an enum"),
            },
        }
    }

    pub fn bundle_decl(&self, id: DefId) -> &ast::BundleDecl {
        match self.item(id).decl {
            ItemDecl::Top(_) => match self.decl(id) {
                Decl::Bundle(d) => d,
                _ => panic!("not a bundle"),
            },
            ItemDecl::Isa { .. } => match self.isa_item(id).unwrap() {
                IsaItem::Bundle(d) => d,
                _ => panic!("not a bundle"),
            },
            ItemDecl::Bus { .. } => panic!("buses have no nested bundles"),
        }
    }

    pub fn const_decl(&self, id: DefId) -> &ast::ConstDecl {
        match self.item(id).decl {
            ItemDecl::Top(_) => match self.decl(id) {
                Decl::Const(d) => d,
                _ => panic!("not a const"),
            },
            ItemDecl::Isa { .. } => match self.isa_item(id).unwrap() {
                IsaItem::Const(d) => d,
                _ => panic!("not a const"),
            },
            ItemDecl::Bus { .. } => panic!("buses have no nested consts"),
        }
    }

    pub fn space_decl(&self, id: DefId) -> &ast::SpaceDecl {
        match self.isa_item(id) {
            Some(IsaItem::Space(d)) => d,
            _ => panic!("not a space"),
        }
    }

    pub fn register_decl(&self, id: DefId) -> &ast::RegisterDecl {
        match self.isa_item(id) {
            Some(IsaItem::Register(d)) => d,
            _ => panic!("not a register"),
        }
    }

    pub fn fault_decl(&self, id: DefId) -> &ast::FaultDecl {
        match self.isa_item(id) {
            Some(IsaItem::Fault(d)) => d,
            _ => panic!("not a fault"),
        }
    }

    pub fn fn_decl(&self, id: DefId) -> &ast::FnDecl {
        match self.isa_item(id) {
            Some(IsaItem::Fn(d)) => d,
            _ => panic!("not a fn"),
        }
    }

    pub fn operand_decl(&self, id: DefId) -> &ast::OperandDecl {
        match self.isa_item(id) {
            Some(IsaItem::Operand(d)) => d,
            _ => panic!("not an operand"),
        }
    }

    pub fn operand_kind_decl(&self, id: DefId) -> &ast::OperandKindDecl {
        match self.isa_item(id) {
            Some(IsaItem::OperandKind(d)) => d,
            _ => panic!("not an operand kind"),
        }
    }

    pub fn instruction_decl(&self, id: DefId) -> &ast::InstructionDecl {
        match self.isa_item(id) {
            Some(IsaItem::Instruction(d)) => d,
            _ => panic!("not an instruction"),
        }
    }

    pub fn latch_decl(&self, id: DefId) -> &ast::LatchDecl {
        match self.isa_item(id) {
            Some(IsaItem::Latch(d)) => d,
            _ => panic!("not a latch"),
        }
    }

    pub fn transaction_decl(&self, id: DefId) -> &ast::TransactionDecl {
        match self.bus_item(id) {
            Some(BusItem::Transaction(d)) => d,
            _ => panic!("not a transaction"),
        }
    }

    pub fn signal_decl(&self, id: DefId) -> &ast::SignalDecl {
        match self.bus_item(id) {
            Some(BusItem::Signal(d)) => d,
            _ => panic!("not a signal"),
        }
    }

    pub fn module_of(&self, id: DefId) -> &Module {
        &self.modules[self.item(id).module]
    }

    /// Look a single name up in a module: own items first, then imports.
    pub fn lookup(&self, module: ModuleId, name: &str) -> Option<DefId> {
        let m = &self.modules[module];
        m.scope
            .get(name)
            .or_else(|| m.imports.get(name))
            .or_else(|| m.inherit.iter().find_map(|&b| self.modules[b].scope.get(name).or_else(|| self.modules[b].imports.get(name))))
            .or_else(|| self.prelude.and_then(|p| self.modules[p].scope.get(name)))
            .copied()
    }

    /// Look a name up inside a namespace (isa or bus) scope.
    pub fn lookup_in_ns(&self, ns: DefId, name: &str) -> Option<ScopeEntry> {
        self.ns_scopes.get(&ns).and_then(|s| s.get(name)).copied()
    }

    /// Display name of an item.
    pub fn item_name(&self, id: DefId) -> String {
        self.item(id).name.clone()
    }

    /// Items of a kind, in definition order.
    pub fn items_of(&self, kind: ItemKind) -> impl Iterator<Item = DefId> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter(move |(_, it)| it.kind == kind)
            .map(|(i, _)| DefId(i as u32))
    }

    /// Nested items of an isa, of one kind, in definition order.
    pub fn isa_items_of(&self, isa: DefId, kind: ItemKind) -> impl Iterator<Item = DefId> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter(move |(_, it)| {
                it.kind == kind && matches!(it.decl, ItemDecl::Isa { isa: p, .. } if p == isa)
            })
            .map(|(i, _)| DefId(i as u32))
    }

    /// Nested items of a bus, of one kind, in definition order.
    pub fn bus_items_of(&self, bus: DefId, kind: ItemKind) -> impl Iterator<Item = DefId> + '_ {
        self.items
            .iter()
            .enumerate()
            .filter(move |(_, it)| {
                it.kind == kind && matches!(it.decl, ItemDecl::Bus { bus: p, .. } if p == bus)
            })
            .map(|(i, _)| DefId(i as u32))
    }
}

/// `path/to/alu.machine` → `alu`.
pub fn module_name(file_name: &str) -> String {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name);
    stem.to_string()
}

/// The file name of the prelude module.
pub const PRELUDE_NAME: &str = "<prelude>";

/// What every program sees without a `use` (SPEC 11.2c).
pub const PRELUDE: &str = r#"
/// A processor's execution-unit schedule for one instruction (SPEC 11.2c).
bundle Schedule {
    /// work[0] before the first step, work[i] after step i.
    work: [u16; 9],
    /// 1 access, 2 jump, 3 branch; 0 past the last step.
    step: [u2; 8],
    /// How many accesses an `access` step stands for (`access * n`; 1
    /// otherwise), with no work between them.
    count: [u8; 8],
    steps: u4,
    // Filled by the interpreter:
    /// Bytes decoded, prefixes included.
    length: u8,
    /// Extra decoder clocks on each byte, from the timing table's
    /// `decode` entries for the operand formats the bytes belong to.
    decode: [u4; 16],
    /// Where the instruction started and where execution continues.
    start: u64,
    next: u64,
    /// Bytes the stream holds from `next` before its segment ends
    /// (`istream { limit ...; }`; all ones without one).
    room: u32,
    halted: bool,
}
"#;
