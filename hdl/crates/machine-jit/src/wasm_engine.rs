//! The engine for `wasm32`: a run is written as a WebAssembly module
//! (`wasm::Wasm`) and handed to the host, which makes a module of the
//! bytes, links it to this module's memory and table of functions, and
//! puts its `run` in the table: the run's code is that index, which is
//! what a function's address is here.
//!
//! The host supplies two imports (module `env`):
//! `machine_jit_install(bytes, len) -> index` (0: it could not) and
//! `machine_jit_clear()` (every run installed since the last is dropped:
//! their indices may be used again).

use crate::{compile_wasm, Call, Clock, Em, N, V};

extern "C" {
    fn machine_jit_install(bytes: *const u8, len: usize) -> u32;
    fn machine_jit_clear();
}

/// Compiles runs. Code lives until the engine is reset (`clear`).
#[derive(Default)]
pub struct Engine {
    /// The machine's clock, for the runs compiled from now on (`Clock`).
    pub clock: Option<Clock>,
    /// The tier the runs compiled from now on are compiled at (the host
    /// has its own tiers: one form is written).
    pub tier: u8,
    count: usize,
}

/// A copy of a machine starts with no compiled code.
impl Clone for Engine {
    fn clone(&self) -> Self {
        Engine::default()
    }
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Engine({} runs compiled)", self.count)
    }
}

impl Engine {
    /// How many runs are compiled.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Forget every compiled run. None may be running.
    pub fn clear(&mut self) {
        if self.count != 0 {
            // SAFETY: the host's import; the caller has no compiled code on
            // the stack, and drops every index it was given.
            unsafe { machine_jit_clear() };
        }
        self.count = 0;
    }

    /// As the native engine's.
    pub fn compile(&mut self, calls: &[Call]) -> Option<usize> {
        self.compile_with(calls.len(), calls.len(), |e, k| {
            let r = e.call(calls[k].run, &[(V::K(calls[k].arg as u128), N::U64)], N::U32, false);
            e.exit_on(r);
        })
    }

    /// The function for a run of `steps` steps (as the native engine's):
    /// its index in this module's table. None if the run needs what the
    /// writer does not write, or the host could not make the module.
    pub fn compile_with(&mut self, steps: usize, entries: usize, emit: impl FnMut(&mut Em, usize)) -> Option<usize> {
        let (bytes, _, _) = compile_wasm(steps, entries, self.clock, emit)?;
        // SAFETY: the host's import, given this module's own bytes.
        let index = unsafe { machine_jit_install(bytes.as_ptr(), bytes.len()) };
        if index == 0 {
            return None;
        }
        self.count += 1;
        Some(index as usize)
    }
}
