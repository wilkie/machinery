//! `machine`: the Machine language command-line driver.
//!
//! ```text
//! machine check [--message-format=text|json] [--syntax-only] <file>...
//! machine dump-ast <file>
//! ```

use std::process::ExitCode;

mod corpus;

use machine_sema::check_files;
use machine_syntax::{parse, Severity, SourceFile};

const USAGE: &str = "\
Usage:
  machine check [--message-format=text|json] [--syntax-only] <file.machine>...
  machine build --isa <Name> --out <dir> <file.machine>...
  machine build --system <Name> [--profile <name>] --out <dir> <file.machine>...
  machine test --isa <Name> <file.machine>...
  machine vectors --isa <Name> [--filter 00,80.] [--max-failures N] [--quiet] [--timing | --fit] <file.machine>...
  machine shader --unit <Name>[,<Name<8>>...] --out <dir> [--check <crate> [--count N]] <file.machine>...
  machine conform --system <Name> --profiles a[,b,...] --harness <test.rs> --test <name> [--out <dir>] [--reuse] [--record-states <dir> | --from-states <dir>] <file.machine>...
  machine conform --corpus <manifest> [--profiles a[,b,...]] [--out <dir>] [--record] [--derive]
  machine dump-ast <file.machine>

Commands:
  check      Parse and check the given files as one program; report diagnostics.
             Files refer to each other with `use <stem>::{...}`, so pass every
             file of the program.
  build      Check, then generate the Rust interpreter crate for an isa into <dir>;
             with --system, the crate for a system (its processor's interpreter,
             every component model and the system that links them).
  test       Check, generate the interpreter into target/machine/<isa>, and run
             its tests (the `test ... on <Isa>` blocks) with cargo.
  vectors    Check, generate, and run the isa's `vectors` (hardware-captured
             test vectors) through the interpreter in release mode. With
             --timing, compare the isa's timing table with the cycle traces;
             with --fit, suggest timing entries from them.
  conform    Build the system under each profile (and those they keep of),
             run the harness's test on each (a Rust test file that drives
             the machine and, with CONFORM_OUT set, writes
             `System::observe_run()` there at its end; its workload comes
             from the environment), and compare each profile's observations
             with the profile it `keeps of` (else the first named), entry
             for entry, by what it says it keeps (`equal`, `within N rows`,
             `free`; unnamed: equal). Fails if anything is not kept.
             `--record-states` has the first run save the machine's state
             as it goes (the harness's STATE_SAVE); `--from-states` runs
             every profile from each saved state (STATE_LOAD) and says in
             how many of those stretches each claim was kept.
             `--corpus` takes all of that from a manifest: the system, its
             files, the harness, the media (each by its SHA-256) and the
             workload; the profile it names derives the states from
             power-on, they are checked against the fingerprints it
             records (`--record` writes them), and every profile is run
             from each (`--derive`: the states only, their directory
             printed).
  dump-ast   Parse one file and print its syntax tree (debug form).

Options:
  --message-format=json   One JSON object per diagnostic on stdout.
  --syntax-only           Stop after parsing.
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Text,
    Json,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    match command.as_str() {
        "check" => check(&args[1..]),
        "build" => build(&args[1..], false),
        "test" => build(&args[1..], true),
        "vectors" => build(&args[1..], true),
        "conform" => conform(&args[1..]),
        "shader" => shader(&args[1..]),
        "dump-ast" => dump_ast(&args[1..]),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("unknown command `{other}`\n");
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn load(path: &str) -> Option<SourceFile> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(SourceFile::new(path, text)),
        Err(e) => {
            eprintln!("error: cannot read `{path}`: {e}");
            None
        }
    }
}

fn check(args: &[String]) -> ExitCode {
    let mut format = Format::Text;
    let mut syntax_only = false;
    let mut paths = Vec::new();
    for a in args {
        if let Some(f) = a.strip_prefix("--message-format=") {
            format = match f {
                "text" => Format::Text,
                "json" => Format::Json,
                _ => {
                    eprintln!("error: unknown message format `{f}` (expected `text` or `json`)");
                    return ExitCode::from(2);
                }
            };
        } else if a == "--syntax-only" {
            syntax_only = true;
        } else if a.starts_with('-') {
            eprintln!("error: unknown option `{a}`");
            return ExitCode::from(2);
        } else {
            paths.push(a.clone());
        }
    }
    if paths.is_empty() {
        eprintln!("error: no input files\n");
        eprint!("{USAGE}");
        return ExitCode::from(2);
    }

    let mut files = Vec::new();
    for p in &paths {
        match load(p) {
            Some(f) => files.push(f),
            None => return ExitCode::FAILURE,
        }
    }

    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut emit = |file: &SourceFile, d: &machine_syntax::Diagnostic| {
        match d.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
        }
        match format {
            Format::Text => eprintln!("{}", d.render_text(file)),
            Format::Json => println!("{}", d.render_json(file)),
        }
    };

    if syntax_only {
        for file in &files {
            let parsed = parse(&file.text);
            for d in parsed.diagnostics.iter() {
                emit(file, d);
            }
            if format == Format::Text && parsed.diagnostics.is_empty() {
                eprintln!(
                    "{}: syntax ok ({} declarations)",
                    file.name,
                    parsed.file.decls.len()
                );
            }
        }
    } else {
        let checked = check_files(files);
        for (m, diags) in checked.diagnostics.iter().enumerate() {
            let file = &checked.program.modules[m].file;
            for d in diags.iter() {
                emit(file, d);
            }
        }
        if format == Format::Text {
            for (m, module) in checked.program.modules.iter().enumerate() {
                if Some(m) == checked.program.prelude {
                    continue;
                }
                if checked.diagnostics[m].is_empty() {
                    let skipped: Vec<String> = checked
                        .skipped
                        .iter()
                        .filter(|s| s.module == m)
                        .map(|s| format!("{} {}", s.kind, s.name))
                        .collect();
                    if skipped.is_empty() {
                        eprintln!("{}: ok", module.file.name);
                    } else {
                        eprintln!(
                            "{}: ok (not yet checked: {})",
                            module.file.name,
                            skipped.join(", ")
                        );
                    }
                }
            }
            let instructions: usize = checked.hir.isas.iter().map(|i| i.instructions.len()).sum();
            let models = checked
                .hir
                .components
                .iter()
                .filter(|c| c.model.is_some())
                .count();
            eprintln!(
                "checked {} unit instance(s), {} isa(s) with {} instruction(s), {} bus(es), {} component(s) ({} with a model), {} test(s)",
                checked.hir.units.len(),
                checked.hir.isas.len(),
                instructions,
                checked.hir.buses.len(),
                checked.hir.components.len(),
                models,
                checked.hir.tests.len()
            );
        }
    }
    if format == Format::Text && (errors > 0 || warnings > 0) {
        eprintln!("{errors} error(s), {warnings} warning(s)");
    }
    if errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn dump_ast(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("error: dump-ast takes one file");
        return ExitCode::from(2);
    };
    let Some(file) = load(path) else {
        return ExitCode::FAILURE;
    };
    let parsed = parse(&file.text);
    for d in parsed.diagnostics.iter() {
        eprintln!("{}", d.render_text(&file));
    }
    println!("{:#?}", parsed.file);
    if parsed.diagnostics.has_errors() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `machine build` / `machine test`.
fn build(args: &[String], run_tests: bool) -> ExitCode {
    let vectors_mode = std::env::args().nth(1).as_deref() == Some("vectors");
    let mut isa = None;
    let mut system: Option<String> = None;
    let mut profile: Option<String> = None;
    let mut out_dir = None;
    let mut paths = Vec::new();
    let mut passthrough: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--isa" {
            isa = args.get(i + 1).cloned();
            i += 2;
            continue;
        }
        if !run_tests && (a == "--system" || a == "--profile") {
            let v = args.get(i + 1).cloned();
            if a == "--system" {
                system = v;
            } else {
                profile = v;
            }
            i += 2;
            continue;
        }
        if let Some(v) = a.strip_prefix("--isa=") {
            isa = Some(v.to_string());
        } else if a == "--out" {
            out_dir = args.get(i + 1).cloned();
            i += 2;
            continue;
        } else if let Some(v) = a.strip_prefix("--out=") {
            out_dir = Some(v.to_string());
        } else if vectors_mode && (a == "--filter" || a == "--max-failures" || a == "--dir") {
            passthrough.push(a.clone());
            if let Some(v) = args.get(i + 1) {
                passthrough.push(v.clone());
            }
            i += 2;
            continue;
        } else if vectors_mode && (a == "--quiet" || a == "--timing" || a == "--fit") {
            passthrough.push(a.clone());
        } else if a.starts_with('-') {
            eprintln!("error: unknown option `{a}`");
            return ExitCode::from(2);
        } else {
            paths.push(a.clone());
        }
        i += 1;
    }
    let Some(isa) = isa.or_else(|| system.clone()) else {
        eprintln!("error: `--isa <Name>` (or, for `build`, `--system <Name>`) is required");
        return ExitCode::from(2);
    };
    if paths.is_empty() {
        eprintln!("error: no input files");
        return ExitCode::from(2);
    }
    let mut files = Vec::new();
    for p in &paths {
        match load(p) {
            Some(f) => files.push(f),
            None => return ExitCode::FAILURE,
        }
    }
    let checked = check_files(files);
    for (m, diags) in checked.diagnostics.iter().enumerate() {
        let file = &checked.program.modules[m].file;
        for d in diags.iter() {
            eprintln!("{}", d.render_text(file));
        }
    }
    if checked.has_errors() {
        eprintln!("not generating: the program has errors");
        return ExitCode::FAILURE;
    }
    let generated = match &system {
        Some(sys) => machine_model::generate_system(&checked, sys, profile.as_deref()),
        None => machine_model::generate_isa(&checked, &isa),
    };
    let src = match generated {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    // The runtime crate lives next to this binary's source tree.
    let runtime = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("machine-runtime");
    let runtime = runtime.canonicalize().unwrap_or(runtime);
    let name = machine_model::crate_name(&isa);
    let crate_ = machine_model::package(&name, src, &runtime);
    let dir = match out_dir {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::PathBuf::from("target")
            .join("machine")
            .join(&name),
    };
    if let Err(e) = machine_model::write_crate(&dir, &crate_) {
        eprintln!("error: cannot write `{}`: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    eprintln!(
        "generated {} ({} lines) into {}",
        name,
        crate_.lib_rs.lines().count(),
        dir.display()
    );
    if !run_tests {
        return ExitCode::SUCCESS;
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = std::process::Command::new(cargo);
    if vectors_mode {
        if crate_.vectors_bin.is_none() {
            eprintln!("error: isa `{isa}` has no `vectors` declaration");
            return ExitCode::FAILURE;
        }
        cmd.args([
            "run",
            "--quiet",
            "--release",
            "--features",
            "vectors",
            "--bin",
            "vectors",
            "--manifest-path",
        ])
        .arg(dir.join("Cargo.toml"))
        .arg("--")
        .args(&passthrough);
    } else {
        cmd.arg("test")
            .arg("--manifest-path")
            .arg(dir.join("Cargo.toml"));
    }
    let status = cmd.status();
    match status {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: cannot run cargo: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `machine conform`: the same run under several profiles, their
/// observations compared entry for entry, each profile against the one it
/// `keeps of` (the first profile named, when it says none) and by what it
/// says it keeps (an observable it does not name: equal).
/// `machine shader --unit A[,B<8>...] --out <dir> [--check <crate> [--count N]] <files>`:
/// the units as WGSL (`units.wgsl`); with `--check`, also a compute shader
/// that makes them over a buffer of arguments (`check.wgsl`) and a Rust
/// test for the crate of that name that holds the same units
/// (`shader_vectors.rs`), which writes the arguments and the results the
/// shader's are to equal.
fn shader(args: &[String]) -> ExitCode {
    let (mut units, mut out_dir, mut check, mut count, mut paths) = (Vec::new(), None, None, 4096usize, Vec::new());
    let mut kernel: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--unit" => units.extend(args.get(i + 1).map(|v| split_units(v)).unwrap_or_default()),
            "--kernel" => kernel = args.get(i + 1).cloned(),
            "--out" => out_dir = args.get(i + 1).cloned(),
            "--check" => check = args.get(i + 1).cloned(),
            "--count" => count = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(count),
            a if a.starts_with('-') => {
                eprintln!("error: unknown option `{a}`");
                return ExitCode::from(2);
            }
            a => {
                paths.push(a.to_string());
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    let (Some(out_dir), false, false) = (out_dir, units.is_empty() && kernel.is_none(), paths.is_empty()) else {
        eprintln!("error: `machine shader --unit <Name>[,...] --out <dir> <files>`");
        return ExitCode::from(2);
    };
    let mut files = Vec::new();
    for p in &paths {
        match load(p) {
            Some(f) => files.push(f),
            None => return ExitCode::FAILURE,
        }
    }
    let checked = check_files(files);
    for (m, diags) in checked.diagnostics.iter().enumerate() {
        let file = &checked.program.modules[m].file;
        for d in diags.iter() {
            eprintln!("{}", d.render_text(file));
        }
    }
    if checked.has_errors() {
        eprintln!("not generating: the program has errors");
        return ExitCode::FAILURE;
    }
    // A model fn as a kernel: the compute shader, and Rust that hands a
    // host what it reads (for the crate named by `--check`).
    if let Some(k) = &kernel {
        let made = match machine_model::generate_kernel(&checked, k) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        };
        let dir = std::path::Path::new(&out_dir);
        let files = [("kernel.wgsl", made.wgsl.clone()), ("kernel_inputs.rs", machine_model::shader_kernel_inputs(&made, check.as_deref().unwrap_or("crate")))];
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|_| files.iter().try_for_each(|(n, t)| std::fs::write(dir.join(n), t))) {
            eprintln!("error: {out_dir}: {e}");
            return ExitCode::FAILURE;
        }
        println!("{k} written as a kernel into {out_dir} ({} lines; {} words of state, {} memories)", made.wgsl.lines().count(), made.state.len(), made.mems.len());
        return ExitCode::SUCCESS;
    }
    let sh = match machine_model::generate_shader(&checked, &units) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let dir = std::path::Path::new(&out_dir);
    let mut written = vec![("units.wgsl", sh.wgsl.clone())];
    if let Some(krate) = &check {
        written.push(("check.wgsl", machine_model::shader_checking(&sh)));
        written.push(("shader_vectors.rs", machine_model::shader_vectors_test(&sh, krate, count)));
    }
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("error: {out_dir}: {e}");
        return ExitCode::FAILURE;
    }
    for (name, text) in &written {
        if let Err(e) = std::fs::write(dir.join(name), text) {
            eprintln!("error: {name}: {e}");
            return ExitCode::FAILURE;
        }
    }
    println!("{} unit(s) written as WGSL into {out_dir} ({} lines)", sh.units.len(), sh.wgsl.lines().count());
    ExitCode::SUCCESS
}

/// `A,B<8,16>,C`: the commas between names, not those within an instance's arguments.
fn split_units(v: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0);
    for c in v.chars() {
        match c {
            '<' => { depth += 1; cur.push(c) }
            '>' => { depth -= 1; cur.push(c) }
            ',' if depth == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn conform(args: &[String]) -> ExitCode {
    use machine_runtime::observe::Run;
    use machine_sema::hir::KeepRel;
    let mut reuse = false;
    let mut record: Option<String> = None;
    let mut from: Option<String> = None;
    let mut system = None;
    let mut profiles: Vec<String> = Vec::new();
    let mut harness = None;
    // (A corpus's `harness FILE as CRATE`.)
    let mut harness_as: Option<String> = None;
    let mut test = None;
    let mut out_dir = None;
    let mut paths = Vec::new();
    let mut corpus_path: Option<String> = None;
    let mut record_corpus = false;
    let mut derive_only = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let v = args.get(i + 1).cloned();
        match a {
            // `--corpus <manifest>`: the system, its files, the harness,
            // the media and the workload from a manifest (`corpus`); the
            // states derived from power-on by the profile it names, checked
            // against its fingerprints (`--record`: written to it), then
            // every profile run from each.
            "--corpus" => corpus_path = v,
            "--record" => {
                record_corpus = true;
                i += 1;
                continue;
            }
            // (`--derive`: the corpus's states derived and checked, no
            // profile compared: for what else runs from them.)
            "--derive" => {
                derive_only = true;
                i += 1;
                continue;
            }
            "--system" => system = v,
            "--profiles" => profiles = v.unwrap_or_default().split(',').filter(|p| !p.is_empty()).map(str::to_string).collect(),
            "--harness" => harness = v,
            "--test" => test = v,
            "--out" => out_dir = v,
            // `--record-states <dir>`: the first profile run saves the
            // machine's state there as it goes (the harness's STATE_SAVE).
            // `--from-states <dir>`: every profile is run from each state
            // saved there (STATE_LOAD), and each stretch compared.
            "--record-states" => record = v,
            "--from-states" => from = v,
            // The observations of the last run kept, not made again: to
            // try a contract against them.
            "--reuse" => {
                reuse = true;
                i += 1;
                continue;
            }
            _ if a.starts_with('-') => {
                eprintln!("error: unknown option `{a}`");
                return ExitCode::from(2);
            }
            _ => {
                paths.push(a.to_string());
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    let corpus = match &corpus_path {
        Some(p) => match corpus::Manifest::read(std::path::Path::new(p)) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    if let Some(m) = &corpus {
        if reuse || from.is_some() || record.is_some() || !paths.is_empty() || system.is_some() || harness.is_some() || test.is_some() {
            eprintln!("error: `--corpus` names the system, its files, the harness and the states itself (and runs them)");
            return ExitCode::from(2);
        }
        if let Err(e) = m.check_media() {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
        system = Some(m.system.clone());
        harness = Some(m.harness.to_string_lossy().to_string());
        harness_as = m.harness_as.clone();
        test = Some(m.test.clone());
        paths = m.sources.iter().map(|p| p.to_string_lossy().to_string()).collect();
        if profiles.is_empty() {
            profiles = m.profiles.clone();
        }
    }
    let (Some(system), Some(harness), Some(test)) = (system, harness, test) else {
        eprintln!("error: `--system`, `--harness` and `--test` are required");
        return ExitCode::from(2);
    };
    if profiles.is_empty() || paths.is_empty() {
        eprintln!("error: `--profiles` and the system's files are required");
        return ExitCode::from(2);
    }
    let mut files = Vec::new();
    for p in &paths {
        match load(p) {
            Some(f) => files.push(f),
            None => return ExitCode::FAILURE,
        }
    }
    let checked = check_files(files);
    for (m, diags) in checked.diagnostics.iter().enumerate() {
        let file = &checked.program.modules[m].file;
        for d in diags.iter() {
            eprintln!("{}", d.render_text(file));
        }
    }
    if checked.has_errors() {
        eprintln!("not generating: the program has errors");
        return ExitCode::FAILURE;
    }
    let Some(sys) = checked.hir.systems.iter().find(|s| s.name == system) else {
        eprintln!("error: no system named `{system}`");
        return ExitCode::FAILURE;
    };
    if sys.observes.is_empty() {
        eprintln!("error: `{system}` observes nothing (`observe {{ ... }}`)");
        return ExitCode::FAILURE;
    }
    // Each profile against the one it keeps of (else the first named).
    let mut pairs: Vec<(String, String, Vec<(String, KeepRel)>)> = Vec::new();
    for p in &profiles {
        let Some(prof) = sys.profiles.iter().find(|q| &q.name == p) else {
            eprintln!("error: `{system}` has no profile `{p}`");
            return ExitCode::FAILURE;
        };
        match &prof.keeps {
            // (From saved states: what it keeps locally, where it says.)
            Some((of, rels, local)) => {
                let mut r = rels.clone();
                if from.is_some() || corpus.is_some() {
                    for (n, rel) in local {
                        r.retain(|x| &x.0 != n);
                        r.push((n.clone(), rel.clone()));
                    }
                }
                pairs.push((p.clone(), of.clone(), r))
            }
            None if p != &profiles[0] => pairs.push((p.clone(), profiles[0].clone(), Vec::new())),
            None => {}
        }
    }
    let mut to_run: Vec<String> = Vec::new();
    for (p, of, _) in &pairs {
        for x in [of, p] {
            if !to_run.contains(x) {
                to_run.push(x.clone());
            }
        }
    }
    if pairs.is_empty() {
        eprintln!("error: nothing to compare: name two profiles, or one that `keeps of` another");
        return ExitCode::from(2);
    }
    let runtime = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("machine-runtime");
    let runtime = runtime.canonicalize().unwrap_or(runtime);
    let name = machine_model::crate_name(&system);
    let root = out_dir.map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("target").join("machine").join("conform"));
    // (A corpus's media, by the harness's variables, in every run.)
    let media: Vec<(String, std::path::PathBuf)> =
        corpus.iter().flat_map(|m| &m.media).map(|(var, file, _)| (var.clone(), std::fs::canonicalize(file).unwrap_or(file.clone()))).collect();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    // One profile built (once) and its harness run, with `extra` in its
    // environment: the observations it wrote.
    let mut built: Vec<String> = Vec::new();
    let mut run_profile = |profile: &str, extra: &[(&str, std::ffi::OsString)], save_states: bool| -> Result<Run, String> {
        let dir = root.join(format!("{name}-{profile}"));
        if reuse {
            return Run::read(dir.join("observe.bin")).map_err(|e| format!("{profile}: no observations to reuse in `{}` ({e})", dir.display()));
        }
        if !built.iter().any(|b| b == profile) {
            let src = machine_model::generate_system(&checked, &system, Some(profile)).map_err(|e| format!("{profile}: {e}"))?;
            let crate_ = machine_model::package(&name, src, &runtime);
            machine_model::write_crate(&dir, &crate_)
                .and_then(|_| std::fs::create_dir_all(dir.join("tests")))
                .and_then(|_| std::fs::read(&harness))
                // (A harness written for another system's crate finds
                // this one's under that name.)
                .map(|h| match &harness_as {
                    Some(other) if *other != name => {
                        // (After the file's own leading `//!` and `#![..]`
                        // lines, which must stay first.)
                        let text = String::from_utf8_lossy(&h);
                        let at: usize = text.split_inclusive('\n').take_while(|l| l.starts_with("//!") || l.starts_with("#!") || l.trim().is_empty()).map(str::len).sum();
                        format!("{}extern crate {name} as {other};\n{}", &text[..at], &text[at..]).into_bytes()
                    }
                    _ => h,
                })
                .and_then(|h| machine_model::write_changed(&dir.join("tests").join("conform.rs"), &h))
                .map_err(|e| format!("cannot write `{}`: {e}", dir.display()))?;
            eprintln!("conform: {profile}: building");
            built.push(profile.to_string());
        }
        let log = std::fs::canonicalize(&dir).unwrap_or(dir.clone()).join("observe.bin");
        let _ = std::fs::remove_file(&log);
        // (A target directory a profile: builds are not shared.)
        let mut cmd = std::process::Command::new(&cargo);
        cmd.args(["test", "--release", "--quiet", "--test", "conform", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .args(["--", "--include-ignored", "--nocapture", "--exact", &test])
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .env("CONFORM_OUT", &log)
            .stdout(std::process::Stdio::null());
        // (States are saved by the run asked to, and loaded only when given.)
        if !save_states {
            cmd.env_remove("STATE_SAVE");
        }
        cmd.env_remove("STATE_LOAD");
        for (k, v) in &media {
            cmd.env(k, v);
        }
        for (k, v) in extra {
            cmd.env(k, v);
        }
        if !matches!(cmd.status(), Ok(s) if s.success()) {
            return Err(format!("{profile}: the harness failed"));
        }
        Run::read(&log).map_err(|e| format!("{profile}: no observations ({e}): does `{test}` write `observe_run()` to CONFORM_OUT?"))
    };
    // Each profile's run against the one it keeps of, by its contract:
    // per pair and observable, whether kept and what was found.
    let compare = |runs: &[(String, Run)], print: bool| -> Vec<(String, String, bool, u64, u64, u64)> {
        let mut out = Vec::new();
            for (p, of, rels) in &pairs {
            let a = &runs.iter().find(|r| &r.0 == of).unwrap().1;
            let b = &runs.iter().find(|r| &r.0 == p).unwrap().1;
                if print {
                    println!("{p} keeps of {of}:");
                }
            for (name, ea) in &a.observables {
                let Some((_, eb)) = b.observables.iter().find(|o| &o.0 == name) else { continue };
                let rel = rels.iter().find(|r| &r.0 == name).map(|r| r.1.clone()).unwrap_or(KeepRel::Within { rows: 0, cells: false, shift: 0, but: 0, percent: false });
                let by_cells = matches!(rel, KeepRel::Within { cells: true, .. });
                // (A stream's unfinished end is where each run stopped: compared
                // only when both stopped in it alike.)
                let mut n = ea.len().min(eb.len());
                let mut end_note = "";
                if n > 0 && (ea[n - 1].partial || eb[n - 1].partial) && ea[n - 1].hash != eb[n - 1].hash {
                    n -= 1;
                    end_note = " (their unfinished ends apart)";
                }
                let lens = if ea.len() == eb.len() { format!("{n} entries") } else { format!("the first {n} entries of {} and {}", eb.len(), ea.len()) };
                // Two entries: equal, or how many rows differ (cells, for a
                // claim in cells; all of it, when not taken so).
                let diff = |x: &machine_runtime::observe::Entry, y: &machine_runtime::observe::Entry| -> u64 {
                    if x.hash == y.hash {
                        0
                    } else if by_cells {
                        if x.cells.is_empty() || x.cells.len() != y.cells.len() {
                            u64::MAX
                        } else {
                            // (A cell's hash is 16 bits: at least one, the whole differing.)
                            (x.cells.iter().zip(&y.cells).filter(|(r, s)| r != s).count() as u64).max(1)
                        }
                    } else if x.rows.is_empty() || x.rows.len() != y.rows.len() {
                        u64::MAX
                    } else {
                        x.rows.iter().zip(&y.rows).filter(|(r, s)| r != s).count() as u64
                    }
                };
                let unit = if by_cells { "cells" } else { "rows" };
                // (How many cells an entry has, to say a count as a share.)
                let whole = if by_cells { ea.first().map(|e| e.cells.len() as u64).unwrap_or(0) } else { 0 };
                let (rows, shift, but, claim) = match &rel {
                    KeepRel::Free => (0, 0, 0, "free".to_string()),
                    KeepRel::Within { rows, shift, but, percent, .. } => {
                        let mut c = if *rows == 0 { "equal".to_string() } else { format!("within {rows} {unit}") };
                        if *shift != 0 {
                            c.push_str(&format!(" shifted {shift}"));
                        }
                        if *but != 0 {
                            c.push_str(&format!(" but {but}{}", if *percent { "%" } else { "" }));
                        }
                        // (A percentage: of the entries compared.)
                        (*rows, *shift as usize, if *percent { n as u64 * *but / 100 } else { *but }, c)
                    }
                };
                // Each of this profile's entries against the other's nearest
                // (within the shift): the least difference.
                let best: Vec<u64> = (0..n).map(|k| (k.saturating_sub(shift)..(k + shift + 1).min(ea.len())).map(|j| diff(&eb[k], &ea[j])).min().unwrap_or(u64::MAX)).collect();
                let differing = best.iter().filter(|d| **d != 0).count();
                let over = best.iter().filter(|d| **d > rows).count() as u64;
                let worst = best.iter().copied().max().unwrap_or(0);
                let first = best.iter().position(|d| *d != 0);
                let amount = |d: u64| {
                    if d == u64::MAX {
                        "wholly".to_string()
                    } else if whole != 0 {
                        format!("in {d} {unit} of {whole} ({:.2}%)", d as f64 * 100.0 / whole as f64)
                    } else {
                        format!("in {d} {unit}")
                    }
                };
                let ok = matches!(rel, KeepRel::Free) || over <= but;
                let found = match first {
                    None => "all equal".to_string(),
                    Some(k) if matches!(rel, KeepRel::Free) => format!("{differing} differ, the first entry {k} {}, the worst {}", amount(best[k]), amount(worst)),
                    Some(k) => format!("{differing} differ, the first entry {k} {}, the worst {}; {over} past the claim ({but} allowed)", amount(best[k]), amount(worst)),
                };
                if print {
                    println!("  {name} ({claim}): {} over {lens}{end_note}: {found}", if ok { "kept" } else { "NOT KEPT" });
                }
                out.push((format!("{p} keeps of {of}"), format!("{name} ({claim})"), ok, differing as u64, worst, n as u64));
            }
        }
        out
    };
    let mut kept = true;
    // A corpus: its states derived (or those already derived, when they are
    // the ones it names), then as `--from-states`.
    let mut stretch_env: Vec<(&str, std::ffi::OsString)> = Vec::new();
    if let Some(m) = &corpus {
        let dir = root.join("corpus").join(m.name());
        let mut have = corpus::Manifest::derived(&dir);
        // The states kept from a run before are this build's only if the
        // deriving profile's crate, the harness and the run are what made
        // them (a stamp beside them says): a description or a generator
        // that changed derives them again, whatever the manifest names.
        let stamp = {
            let src = match machine_model::generate_system(&checked, &system, Some(&m.from)) {
                Ok(src) => src,
                Err(e) => {
                    eprintln!("error: {}: {e}", m.from);
                    return ExitCode::FAILURE;
                }
            };
            let mut all = src.into_bytes();
            all.extend(std::fs::read(&harness).unwrap_or_default());
            for (k, v) in &m.derive {
                all.extend(format!("\n{k}={v}").bytes());
            }
            for (var, _, sum) in &m.media {
                all.extend(format!("\n{var}:{sum}").bytes());
            }
            format!("{:016x}", corpus::fnv64(&all))
        };
        let stamped = std::fs::read_to_string(dir.join("derived-by")).is_ok_and(|s| s.trim() == stamp);
        if have.is_empty() || !stamped || (!record_corpus && have != m.states) {
            let _ = std::fs::remove_dir_all(&dir);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                eprintln!("error: cannot make `{}`: {e}", dir.display());
                return ExitCode::FAILURE;
            }
            let mut env: Vec<(&str, std::ffi::OsString)> = m.derive.iter().map(|(k, v)| (k.as_str(), v.into())).collect();
            env.push(("STATE_SAVE", std::fs::canonicalize(&dir).unwrap_or(dir.clone()).into()));
            eprintln!("conform: {}: deriving the states of `{}` from power-on", m.from, m.name());
            if let Err(e) = run_profile(&m.from, &env, true) {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
            have = corpus::Manifest::derived(&dir);
            let _ = std::fs::write(dir.join("derived-by"), &stamp);
        }
        if record_corpus {
            if let Err(e) = m.record(&have) {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
            println!("{}: {} states recorded", m.name(), have.len());
        } else if have != m.states {
            // What `from` reaches is not what the manifest says it reaches:
            // the accurate machine (or what a state holds) changed.
            eprintln!("error: `{}` under `{}` does not derive the states the corpus names:", m.name(), m.from);
            for (name, print) in &m.states {
                match have.iter().find(|h| &h.0 == name) {
                    Some(h) if h.1 == *print => {}
                    Some(h) => eprintln!("  {name}: {:016x}, not {print:016x}", h.1),
                    None => eprintln!("  {name}: not derived"),
                }
            }
            for (name, _) in have.iter().filter(|h| !m.states.iter().any(|s| s.0 == h.0)) {
                eprintln!("  {name}: derived, not named");
            }
            eprintln!("  (`--record` writes what it derives now to the manifest, if the change is meant)");
            return ExitCode::FAILURE;
        } else {
            println!("{}: the {} states `{}` derives are those recorded", m.name(), have.len(), m.from);
        }
        if derive_only {
            println!("{}", std::fs::canonicalize(&dir).unwrap_or(dir).display());
            return ExitCode::SUCCESS;
        }
        stretch_env = m.stretch.iter().map(|(k, v)| (k.as_str(), v.into())).collect();
        from = Some(dir.to_string_lossy().to_string());
    }
    match &from {
        // The whole run, each profile from power-on.
        None => {
            let mut runs: Vec<(String, Run)> = Vec::new();
            for (k, profile) in to_run.iter().enumerate() {
                eprintln!("conform: {profile}: running `{test}`");
                let extra: Vec<(&str, std::ffi::OsString)> = match &record {
                    Some(d) if k == 0 => {
                        let _ = std::fs::create_dir_all(d);
                        vec![("STATE_SAVE", std::fs::canonicalize(d).unwrap_or_else(|_| d.into()).into())]
                    }
                    _ => Vec::new(),
                };
                match run_profile(profile, &extra, k == 0 && record.is_some()) {
                    Ok(r) => runs.push((profile.clone(), r)),
                    Err(e) => {
                        eprintln!("error: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            kept &= compare(&runs, true).iter().all(|r| r.2);
        }
        // Each profile from each saved state, a stretch each: how many
        // stretches kept each claim, and the worst found.
        Some(d) => {
            let mut states: Vec<std::path::PathBuf> = std::fs::read_dir(d)
                .map(|it| it.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "bin")).collect())
                .unwrap_or_default();
            states.sort();
            if states.is_empty() {
                eprintln!("error: no saved states (`*.bin`) in `{d}`");
                return ExitCode::FAILURE;
            }
            // (pair, observable) -> stretches kept, stretches, worst rows, the
            // states not kept, entries compared, entries differing.
            let mut tally: Vec<(String, String, u64, u64, u64, Vec<String>, u64, u64)> = Vec::new();
            for st in &states {
                let stname = st.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                eprintln!("conform: from {stname}");
                let mut runs: Vec<(String, Run)> = Vec::new();
                for profile in &to_run {
                    let st = std::fs::canonicalize(st).unwrap_or(st.clone());
                    let mut env = stretch_env.clone();
                    env.push(("STATE_LOAD", st.into()));
                    match run_profile(profile, &env, false) {
                        Ok(r) => runs.push((profile.clone(), r)),
                        Err(e) => {
                            eprintln!("error: {e}");
                            return ExitCode::FAILURE;
                        }
                    }
                }
                for (pair, obs, ok, differing, worst, entries) in compare(&runs, false) {
                    let t = match tally.iter_mut().find(|t| t.0 == pair && t.1 == obs) {
                        Some(t) => t,
                        None => {
                            tally.push((pair.clone(), obs.clone(), 0, 0, 0, Vec::new(), 0, 0));
                            tally.last_mut().unwrap()
                        }
                    };
                    t.3 += 1;
                    t.2 += ok as u64;
                    t.4 = t.4.max(worst);
                    t.6 += entries;
                    t.7 += differing;
                    if !ok {
                        t.5.push(stname.clone());
                    }
                }
            }
            let mut last = String::new();
            for (pair, obs, ok, n, worst, bad, entries, differing) in &tally {
                if *pair != last {
                    println!("{pair}, from {} saved states:", states.len());
                    last = pair.clone();
                }
                let w = match *worst {
                    0 => "all equal".to_string(),
                    u64::MAX => "the worst wholly different".to_string(),
                    w => format!("the worst in {w} {}", if obs.contains(" cells") { "cells" } else { "rows" }),
                };
                let which = if bad.is_empty() { String::new() } else { format!(" (not from {})", bad.iter().take(4).cloned().collect::<Vec<_>>().join(", ")) };
                println!("  {obs}: {} in {ok} of {n} stretches; {differing} of {entries} entries differ; {w}{which}", if ok == n { "kept" } else { "NOT KEPT" });
                kept &= ok == n;
            }
        }
    }
    if kept {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
