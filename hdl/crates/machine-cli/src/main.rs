//! `machine`: the Machine language command-line driver.
//!
//! ```text
//! machine check [--message-format=text|json] [--syntax-only] <file>...
//! machine dump-ast <file>
//! ```

use std::process::ExitCode;

use machine_sema::check_files;
use machine_syntax::{parse, Severity, SourceFile};

const USAGE: &str = "\
Usage:
  machine check [--message-format=text|json] [--syntax-only] <file.machine>...
  machine build --isa <Name> --out <dir> <file.machine>...
  machine build --system <Name> [--profile <name>] --out <dir> <file.machine>...
  machine test --isa <Name> <file.machine>...
  machine vectors --isa <Name> [--filter 00,80.] [--max-failures N] [--quiet] [--timing | --fit] <file.machine>...
  machine conform --system <Name> --profiles a[,b,...] --harness <test.rs> --test <name> [--out <dir>] [--reuse] <file.machine>...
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
fn conform(args: &[String]) -> ExitCode {
    use machine_runtime::observe::Run;
    use machine_sema::hir::KeepRel;
    let mut reuse = false;
    let mut system = None;
    let mut profiles: Vec<String> = Vec::new();
    let mut harness = None;
    let mut test = None;
    let mut out_dir = None;
    let mut paths = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let v = args.get(i + 1).cloned();
        match a {
            "--system" => system = v,
            "--profiles" => profiles = v.unwrap_or_default().split(',').filter(|p| !p.is_empty()).map(str::to_string).collect(),
            "--harness" => harness = v,
            "--test" => test = v,
            "--out" => out_dir = v,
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
            Some((of, rels)) => pairs.push((p.clone(), of.clone(), rels.clone())),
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
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut runs: Vec<(String, Run)> = Vec::new();
    for profile in &to_run {
        let dir = root.join(format!("{name}-{profile}"));
        if reuse {
            match Run::read(dir.join("observe.bin")) {
                Ok(r) => {
                    runs.push((profile.clone(), r));
                    continue;
                }
                Err(e) => {
                    eprintln!("error: {profile}: no observations to reuse in `{}` ({e})", dir.display());
                    return ExitCode::FAILURE;
                }
            }
        }
        let src = match machine_model::generate_system(&checked, &system, Some(profile)) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {profile}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let crate_ = machine_model::package(&name, src, &runtime);
        let written = machine_model::write_crate(&dir, &crate_)
            .and_then(|_| std::fs::create_dir_all(dir.join("tests")))
            .and_then(|_| std::fs::copy(&harness, dir.join("tests").join("conform.rs")).map(|_| ()));
        if let Err(e) = written {
            eprintln!("error: cannot write `{}`: {e}", dir.display());
            return ExitCode::FAILURE;
        }
        let log = std::fs::canonicalize(&dir).unwrap_or(dir.clone()).join("observe.bin");
        let _ = std::fs::remove_file(&log);
        eprintln!("conform: {profile}: building and running `{test}`");
        // (A target directory a profile: builds are not shared.)
        let status = std::process::Command::new(&cargo)
            .args(["test", "--release", "--quiet", "--test", "conform", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .args(["--", "--include-ignored", "--nocapture", "--exact", &test])
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .env("CONFORM_OUT", &log)
            .stdout(std::process::Stdio::null())
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            eprintln!("error: {profile}: the harness failed");
            return ExitCode::FAILURE;
        }
        match Run::read(&log) {
            Ok(r) => runs.push((profile.clone(), r)),
            Err(e) => {
                eprintln!("error: {profile}: no observations ({e}): does `{test}` write `observe_run()` to CONFORM_OUT?");
                return ExitCode::FAILURE;
            }
        }
    }
    let mut kept = true;
    for (p, of, rels) in &pairs {
        let a = &runs.iter().find(|r| &r.0 == of).unwrap().1;
        let b = &runs.iter().find(|r| &r.0 == p).unwrap().1;
        println!("{p} keeps of {of}:");
        for (name, ea) in &a.observables {
            let Some((_, eb)) = b.observables.iter().find(|o| &o.0 == name) else { continue };
            let rel = rels.iter().find(|r| &r.0 == name).map(|r| r.1.clone()).unwrap_or(KeepRel::Within { rows: 0, shift: 0, but: 0, percent: false });
            // (A stream's unfinished end is where each run stopped: compared
            // only when both stopped in it alike.)
            let mut n = ea.len().min(eb.len());
            let mut end_note = "";
            if n > 0 && (ea[n - 1].partial || eb[n - 1].partial) && ea[n - 1].hash != eb[n - 1].hash {
                n -= 1;
                end_note = " (their unfinished ends apart)";
            }
            let lens = if ea.len() == eb.len() { format!("{n} entries") } else { format!("the first {n} entries of {} and {}", eb.len(), ea.len()) };
            // Two entries: equal, or how many rows differ (all of it, when
            // not by rows).
            let diff = |x: &machine_runtime::observe::Entry, y: &machine_runtime::observe::Entry| -> u64 {
                if x.hash == y.hash {
                    0
                } else if x.rows.is_empty() || x.rows.len() != y.rows.len() {
                    u64::MAX
                } else {
                    x.rows.iter().zip(&y.rows).filter(|(r, s)| r != s).count() as u64
                }
            };
            let (rows, shift, but, claim) = match &rel {
                KeepRel::Free => (0, 0, 0, "free".to_string()),
                KeepRel::Within { rows, shift, but, percent } => {
                    let mut c = if *rows == 0 { "equal".to_string() } else { format!("within {rows} rows") };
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
            let amount = |d: u64| if d == u64::MAX { "wholly".to_string() } else { format!("in {d} rows") };
            let ok = matches!(rel, KeepRel::Free) || over <= but;
            let found = match first {
                None => "all equal".to_string(),
                Some(k) if matches!(rel, KeepRel::Free) => format!("{differing} differ, the first entry {k} {}, the worst {}", amount(best[k]), amount(worst)),
                Some(k) => format!("{differing} differ, the first entry {k} {}, the worst {}; {over} past the claim ({but} allowed)", amount(best[k]), amount(worst)),
            };
            println!("  {name} ({claim}): {} over {lens}{end_note}: {found}", if ok { "kept" } else { "NOT KEPT" });
            kept &= ok;
        }
    }
    if kept {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
