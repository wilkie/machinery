//! Built-in functions callable from any body.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// `parity(x: u<N>) -> u1`: XOR of all bits (1 when odd).
    Parity,
    /// `popcount(x: u<N>) -> u<ceil(log2(N+1))>`
    Popcount,
    /// `clz(x: u<N>) -> u<ceil(log2(N+1))>`
    Clz,
    /// `ctz(x: u<N>) -> u<ceil(log2(N+1))>`
    Ctz,
    /// `concat(a, b, ...) -> u<sum of widths>`, first argument most significant.
    Concat,
    /// `replicate(x: u<N>, n) -> u<N*n>`
    Replicate,
    /// `assert(cond: bool, msg?: str)`
    Assert,
    /// `unreachable(msg?: str) -> !`
    Unreachable,
    /// `sync(x)`: cross-clock-domain read (rtl only; typed as identity).
    Sync,
    /// `restarted() -> bool` in a timing expression: this step starts at the
    /// address the previous one did (a repeated string instruction's later
    /// iterations).
    Restarted,
    /// `repeats() -> bool` in a timing expression: this step leaves the
    /// istream's address where it started (a repeating block instruction
    /// that runs again). An entry that uses it is evaluated after the
    /// instruction runs.
    Repeats,
    /// `schedule(w0, step, w1, ...) -> Schedule` in a timing expression
    /// (SPEC 11.2c).
    Schedule,
    /// `conceded("<name>") -> bool`: whether the profile being built
    /// concedes `<name>` (`concede: <name>;` in the profile, SPEC 12):
    /// a constant of the build, false where no profile says so. What it
    /// guards is left out of a build that concedes it.
    Conceded,
    /// `steady(mask, n)` (and `steady(mask, n, clock)`) in a component's
    /// model, while it answers a read: the bits `mask` of what the read
    /// returns stay as they are for `n` more ticks of the component's
    /// clock (its `clock`th, 0 the first), absent a write to it. A hint
    /// (SPEC 8.3c): its arguments are worked out only when something asks.
    Steady,
    /// `step_processor(n) -> u32` in the model of a component that has an isa and is
    /// not the system's processor: that isa's processor stepped on this
    /// component's handlers for `n` cycles of its timing, or until it
    /// halts (`halt`); the cycles spent. The processor's registers are
    /// the model's to read and write between runs (`Isa::REG`).
    Run,
}

impl Builtin {
    pub fn from_name(name: &str) -> Option<Builtin> {
        Some(match name {
            "parity" => Builtin::Parity,
            "popcount" => Builtin::Popcount,
            "clz" => Builtin::Clz,
            "ctz" => Builtin::Ctz,
            "concat" => Builtin::Concat,
            "replicate" => Builtin::Replicate,
            "assert" => Builtin::Assert,
            "unreachable" => Builtin::Unreachable,
            "sync" => Builtin::Sync,
            "restarted" => Builtin::Restarted,
            "repeats" => Builtin::Repeats,
            "schedule" => Builtin::Schedule,
            "conceded" => Builtin::Conceded,
            "steady" => Builtin::Steady,
            "step_processor" => Builtin::Run,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Parity => "parity",
            Builtin::Popcount => "popcount",
            Builtin::Clz => "clz",
            Builtin::Ctz => "ctz",
            Builtin::Concat => "concat",
            Builtin::Replicate => "replicate",
            Builtin::Assert => "assert",
            Builtin::Unreachable => "unreachable",
            Builtin::Sync => "sync",
            Builtin::Restarted => "restarted",
            Builtin::Repeats => "repeats",
            Builtin::Schedule => "schedule",
            Builtin::Conceded => "conceded",
            Builtin::Steady => "steady",
            Builtin::Run => "step_processor",
        }
    }
}

/// Bits needed to hold values `0..=n`.
pub fn bits_for(n: u64) -> u32 {
    if n == 0 {
        1
    } else {
        64 - n.leading_zeros()
    }
}
